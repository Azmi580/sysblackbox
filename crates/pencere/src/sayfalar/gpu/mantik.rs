//! Ekran kartı sayfasının GTK'dan bağımsız hesaplama, görünürlük ve eşleme mantığı.

use ortak::ayar::Ayar;
use ortak::metin::{doldur, metin, Dil, Metin};
use ortak::olcum::{Gpu, GpuEki, GpuIslem, GpuIslemEki, KullanimKapsami};

use crate::bicim::{bayt, oran, temiz_negatif_olmayan, watt, yuzde_tam, yuzde_tamsayi};
use crate::gecmis::EN_COK_GPU_ISLEM;
use crate::renk::Durum;
use crate::sayfalar::KenarOzet;
use crate::veri::gpu_eklerini_esle;

/// Üst özet kartındaki bir bellek bloğunun (VRAM, BIOS ayrılmış RAM veya paylaşımlı RAM) metni.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BellekMetni {
    pub baslik: &'static str,
    pub deger: String,
}

/// Doluluk çubuğu ve geçmiş grafiği içeren bellek kartının görünüm planı.
#[derive(Debug, Clone, PartialEq)]
pub struct BellekKartiPlani {
    pub baslik: &'static str,
    pub grafik_baslik: &'static str,
    pub oran: f64,
    pub yuzde_metni: String,
}

/// Kartın bellek alanlarının (paylaşımlı not, üst bloklar, bellek kartı) tam sunum planı.
#[derive(Debug, Clone, PartialEq)]
pub struct BellekPlani {
    pub paylasimli_not_goster: bool,
    pub ana_bellek_blok: Option<BellekMetni>,
    pub paylasimli_ram_blok: Option<BellekMetni>,
    pub bellek_karti: Option<BellekKartiPlani>,
}

/// `GpuIslem` ile `GpuIslemEki`'nin PID üzerinden birleştirilmiş hali.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EslesmisGpuIslem {
    pub pid: u32,
    pub ad: String,
    pub kullanim_yuzde: Option<u32>,
    pub paylasimli_bellek: Option<u64>,
    pub vram: Option<u64>,
}

/// İşlem listesinde hangi ek sütunların gösterileceğini belirler.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct IslemSutunlari {
    pub yuzde: bool,
    pub ram: bool,
    pub vram: bool,
}

impl IslemSutunlari {
    /// Ek sütunlar (`Kullanım` veya `RAM`) varsa sütun başlık satırı gösterilir;
    /// yalnız `VRAM` varken NVIDIA'nın mevcut sade görünümü korunur.
    pub fn baslik_goster(self) -> bool {
        self.yuzde || self.ram
    }
}

/// Tek bir ekran kartının hangi alt kartlarının görünür olacağını özetler.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KartGorunurlugu {
    pub uykuda_karti: bool,
    pub diger_birimler_karti: bool,
    pub bellek_karti: bool,
    pub isi_guc_karti: bool,
    pub saat_karti: bool,
    pub pcie_karti: bool,
    pub islemler_karti: bool,
    pub bilgi_karti: bool,
}

/// Kartın başlık satırındaki adı biçimlendirir.
pub fn kart_basligi(indeks: usize, coklu: bool, gpu: &Gpu, m: &'static Metin) -> String {
    let ad = gpu.ad.trim();
    if coklu {
        if ad.is_empty() {
            format!("GPU {indeks}")
        } else {
            format!("GPU {indeks} — {ad}")
        }
    } else if ad.is_empty() {
        m.sayfa_gpu.to_owned()
    } else {
        ad.to_owned()
    }
}

fn bellek_deger_metni(
    kullanilan: Option<u64>,
    toplam: Option<u64>,
    dil: Dil,
    m: &'static Metin,
) -> Option<String> {
    match (kullanilan, toplam) {
        (Some(k), Some(t)) if t > 0 => Some(format!("{} / {}", bayt(k, dil), bayt(t, dil))),
        (Some(k), _) => Some(bayt(k, dil)),
        (None, Some(t)) if t > 0 => {
            let boyut_s = bayt(t, dil);
            Some(doldur(m.gpu_toplam_vram, &[("boyut", &boyut_s)]))
        }
        _ => None,
    }
}

/// Kartın paylaşımlı/harici durumuna göre bellek metinlerini ve kart başlıklarını planlar.
///
/// Paylaşımlı kartlarda hiçbir yerde "VRAM" ifadesi kullanılmaz:
/// - `paylasimli_kullanilan/toplam` her zaman "RAM'den kullanıyor" başlığıyla gösterilir.
/// - AMD APU'da `vram_*` alanları doluysa "BIOS'un karta ayırdığı RAM" olarak etiketlenir.
pub fn bellek_planla(gpu: &Gpu, ek: &GpuEki, dil: Dil) -> BellekPlani {
    let m = metin(dil);

    let ana_bellek_blok = bellek_deger_metni(gpu.vram_kullanilan, gpu.vram_toplam, dil, m).map(
        |deger| BellekMetni {
            baslik: if ek.paylasimli {
                m.gpu_bios_ram_kisa
            } else {
                m.gpu_vram_kisa
            },
            deger,
        },
    );

    let paylasimli_ram_blok =
        bellek_deger_metni(ek.paylasimli_kullanilan, ek.paylasimli_toplam, dil, m).map(|deger| {
            BellekMetni {
                baslik: m.gpu_ram_kisa,
                deger,
            }
        });

    let bellek_karti = match (gpu.vram_kullanilan, gpu.vram_toplam) {
        (Some(k), Some(t)) if t > 0 => {
            let o = oran(k, t);
            let (baslik, grafik_baslik) = if ek.paylasimli {
                (m.gpu_kart_bios_ram, m.gpu_bios_ram_gecmisi)
            } else {
                (m.gpu_kart_vram, m.gpu_vram_gecmisi)
            };
            Some(BellekKartiPlani {
                baslik,
                grafik_baslik,
                oran: o,
                yuzde_metni: yuzde_tam((o * 100.0) as f32, dil),
            })
        }
        _ if ek.paylasimli => match (ek.paylasimli_kullanilan, ek.paylasimli_toplam) {
            (Some(k), Some(t)) if t > 0 => {
                let o = oran(k, t);
                Some(BellekKartiPlani {
                    baslik: m.gpu_kart_paylasimli_ram,
                    grafik_baslik: m.gpu_paylasimli_ram_gecmisi,
                    oran: o,
                    yuzde_metni: yuzde_tam((o * 100.0) as f32, dil),
                })
            }
            _ => None,
        },
        _ => None,
    };

    BellekPlani {
        paylasimli_not_goster: ek.paylasimli,
        ana_bellek_blok,
        paylasimli_ram_blok,
        bellek_karti,
    }
}

/// Kullanım yüzdesinin yanında kapsam açıklaması (`KendiSurecleri`) gösterilip gösterilmeyeceği.
pub fn kendi_surecleri_notu_goster(gpu: &Gpu, ek: &GpuEki) -> bool {
    !ek.uykuda
        && gpu.kullanim_yuzde.is_some()
        && ek.kullanim_kapsami == KullanimKapsami::KendiSurecleri
}

/// Güç değerini biçimlendirir; AMD APU gibi işlemciyi de içeren kartlarda not ekler.
pub fn guc_metni(guc_w: Option<f32>, guc_cpu_dahil: bool, dil: Dil) -> Option<String> {
    let w = guc_w.and_then(temiz_negatif_olmayan)?;
    let guc_s = watt(w, dil);
    if guc_cpu_dahil {
        Some(doldur(metin(dil).gpu_guc_cpu_dahil, &[("guc", &guc_s)]))
    } else {
        Some(guc_s)
    }
}

/// Fan devir (RPM) satırını biçimlendirir.
pub fn fan_devir_metni(fan_devir: Option<u32>, m: &'static Metin) -> Option<String> {
    let devir = fan_devir?;
    let devir_s = devir.to_string();
    Some(doldur(m.gpu_fan_devir_deger, &[("devir", &devir_s)]))
}

/// Sürücü satırının başlığını ve değerini üretir (`Gpu::surucu` + `GpuEki::cekirdek_surucusu`).
pub fn surucu_satiri(gpu: &Gpu, ek: &GpuEki, m: &'static Metin) -> Option<(&'static str, String)> {
    let surucu = gpu
        .surucu
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let cekirdek = ek
        .cekirdek_surucusu
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    match (surucu, cekirdek) {
        (Some(s), Some(c)) if !s.eq_ignore_ascii_case(c) => {
            Some((m.gpu_surucu_surumu, format!("{s} ({c})")))
        }
        (Some(s), _) => Some((m.gpu_surucu_surumu, s.to_owned())),
        (None, Some(c)) => Some((m.gpu_cekirdek_surucusu, c.to_owned())),
        (None, None) => None,
    }
}

/// `Gpu::islemler` ile `GpuEki::islemler` listelerini PID üzerinden eşler.
pub fn islemleri_esle(islemler: &[GpuIslem], ekler: &[GpuIslemEki]) -> Vec<EslesmisGpuIslem> {
    islemler
        .iter()
        .take(EN_COK_GPU_ISLEM)
        .map(|islem| {
            let ek = ekler.iter().find(|e| e.pid == islem.pid);
            EslesmisGpuIslem {
                pid: islem.pid,
                ad: islem.ad.clone(),
                kullanim_yuzde: ek.and_then(|e| e.kullanim_yuzde),
                paylasimli_bellek: ek.and_then(|e| e.paylasimli_bellek),
                vram: islem.vram,
            }
        })
        .collect()
}

/// Kartın işlem listesinde hangi sütunların gösterileceğini belirler.
///
/// Paylaşımlı (VRAM'siz) kartlarda VRAM sütunu gösterilmez.
pub fn islem_sutunlari(eslesmis: &[EslesmisGpuIslem], ek: &GpuEki) -> IslemSutunlari {
    IslemSutunlari {
        yuzde: eslesmis.iter().any(|i| i.kullanim_yuzde.is_some()),
        ram: eslesmis.iter().any(|i| i.paylasimli_bellek.is_some()),
        vram: !ek.paylasimli && eslesmis.iter().any(|i| i.vram.is_some()),
    }
}

/// Bir karttaki hangi alt kartların görünür olması gerektiğini hesaplar.
pub fn kart_gorunurlugu(gpu: &Gpu, ek: &GpuEki, dil: Dil) -> KartGorunurlugu {
    if ek.uykuda {
        return KartGorunurlugu {
            uykuda_karti: true,
            diger_birimler_karti: false,
            bellek_karti: false,
            isi_guc_karti: false,
            saat_karti: false,
            pcie_karti: false,
            islemler_karti: false,
            bilgi_karti: false,
        };
    }

    let m = metin(dil);
    let diger_birimler_karti = gpu.bellek_denetleyici_yuzde.is_some()
        || gpu.kodlayici_yuzde.is_some()
        || gpu.cozucu_yuzde.is_some()
        || ek.video_yuzde.is_some();

    let bellek_karti = bellek_planla(gpu, ek, dil).bellek_karti.is_some();

    let isi_guc_karti = gpu.sicaklik_c.is_some()
        || ek.sicaklik_nokta_c.is_some()
        || ek.sicaklik_bellek_c.is_some()
        || gpu.yavaslama_sicakligi_c.is_some()
        || gpu.guc_w.and_then(temiz_negatif_olmayan).is_some()
        || gpu
            .guc_siniri_w
            .and_then(temiz_negatif_olmayan)
            .is_some_and(|s| s > 0.0)
        || gpu.fan_yuzde.is_some()
        || ek.fan_devir.is_some();

    let saat_karti = gpu.cekirdek_mhz.is_some()
        || gpu.cekirdek_en_cok_mhz.is_some()
        || gpu.bellek_mhz.is_some()
        || gpu.bellek_en_cok_mhz.is_some()
        || gpu.performans_durumu.is_some();

    let pcie_karti = gpu.pcie_nesil.is_some()
        || gpu.pcie_hat.is_some()
        || gpu.pcie_gonderim_bayt_sn.is_some()
        || gpu.pcie_alim_bayt_sn.is_some();

    let islemler_karti = !gpu.islemler.is_empty();

    let mimari_var = gpu
        .mimari
        .as_deref()
        .map(str::trim)
        .is_some_and(|s| !s.is_empty());
    let surucu_var = surucu_satiri(gpu, ek, m).is_some();
    let kisitlama_var = gpu.kisitlama_nedenleri.iter().any(|s| !s.trim().is_empty());
    let bilgi_karti = mimari_var || surucu_var || kisitlama_var;

    KartGorunurlugu {
        uykuda_karti: false,
        diger_birimler_karti,
        bellek_karti,
        isi_guc_karti,
        saat_karti,
        pcie_karti,
        islemler_karti,
        bilgi_karti,
    }
}

/// Kenar çubuğundaki GPU özetini `ayar.gpu_secimi` ile seçilen karta göre üretir.
pub fn kenar_ozeti_hesapla(gpular: &[Gpu], ekler: &[GpuEki], ayar: &Ayar, dil: Dil) -> KenarOzet {
    let m = metin(dil);
    if gpular.is_empty() {
        return KenarOzet {
            metin: m.durum_yok.to_owned(),
            durum: None,
        };
    }

    let eslenmis = gpu_eklerini_esle(gpular, ekler);
    let secilen = ayar.gpu_secimi.sec(&eslenmis);
    let gpu = gpular.get(secilen).unwrap_or(&gpular[0]);
    let ek = eslenmis.get(secilen).unwrap_or(&eslenmis[0]);

    if ek.uykuda {
        return KenarOzet {
            metin: m.gpu_uykuda_rozet.to_owned(),
            durum: None,
        };
    }

    let mut parcalar: Vec<String> = Vec::new();
    if let Some(k) = gpu.kullanim_yuzde {
        parcalar.push(yuzde_tamsayi(k, dil));
    }
    let mut durum = Durum::Normal;
    if let Some(s) = gpu.sicaklik_c {
        durum = Durum::esikten(
            s as f64,
            ayar.gpu_sicaklik_uyari_c as f64,
            ayar.gpu_sicaklik_kritik_c as f64,
        );
        parcalar.push(format!("{s}°C"));
        if durum != Durum::Normal {
            parcalar.push(durum.yazi(m).to_owned());
        }
    }
    let metin_s = if parcalar.is_empty() {
        m.durum_etkin.to_owned()
    } else {
        parcalar.join(" · ")
    };

    KenarOzet {
        metin: metin_s,
        durum: Some(durum),
    }
}

#[cfg(test)]
mod testler {
    use super::*;
    use crate::veri::{demo_olcum_uret, gpu_kimligi, DemoKipi};
    use ortak::olcum::GpuSatici;

    const MIB: u64 = 1024 * 1024;
    const GIB: u64 = 1024 * MIB;

    #[test]
    fn kart_kimligi_pci_yoksa_sira_ve_ad_kullanir() {
        let gpu = Gpu {
            ad: "Intel UHD".to_owned(),
            ..Default::default()
        };
        let pci_li = GpuEki {
            pci: " 0000:00:02.0 ".to_owned(),
            ..Default::default()
        };
        let pci_siz = GpuEki::default();

        assert_eq!(gpu_kimligi(1, &gpu, &pci_li), "0000:00:02.0");
        assert_eq!(gpu_kimligi(1, &gpu, &pci_siz), "1:Intel UHD");
    }

    #[test]
    fn intel_paylasimli_kartta_vram_denmez_ve_isi_guc_gizlenir() {
        let gpu = Gpu {
            ad: "Intel UHD Graphics 630".to_owned(),
            kullanim_yuzde: Some(18),
            cekirdek_mhz: Some(800),
            cekirdek_en_cok_mhz: Some(1_150),
            islemler: vec![GpuIslem {
                pid: 42,
                ad: "firefox".to_owned(),
                vram: None,
            }],
            ..Default::default()
        };
        let ek = GpuEki {
            satici: GpuSatici::Intel,
            paylasimli: true,
            pci: "0000:00:02.0".to_owned(),
            cekirdek_surucusu: Some("i915".to_owned()),
            kullanim_kapsami: KullanimKapsami::KendiSurecleri,
            paylasimli_kullanilan: Some(640 * MIB),
            video_yuzde: Some(12),
            islemler: vec![GpuIslemEki {
                pid: 42,
                kullanim_yuzde: Some(15),
                paylasimli_bellek: Some(300 * MIB),
            }],
            ..Default::default()
        };

        for dil in [Dil::Tr, Dil::En] {
            let plan = bellek_planla(&gpu, &ek, dil);
            assert!(plan.paylasimli_not_goster);
            assert!(plan.ana_bellek_blok.is_none());
            let ram = plan.paylasimli_ram_blok.expect("paylaşımlı RAM bloğu olmalı");
            assert!(!ram.baslik.contains("VRAM"));
            assert!(plan.bellek_karti.is_none());

            let gor = kart_gorunurlugu(&gpu, &ek, dil);
            assert!(!gor.uykuda_karti);
            assert!(gor.diger_birimler_karti, "video_yuzde görünmeli");
            assert!(!gor.isi_guc_karti, "Intel'de sıcaklık/güç yok, kart gizli");
            assert!(gor.saat_karti);
            assert!(!gor.pcie_karti);
            assert!(gor.islemler_karti);
            assert!(gor.bilgi_karti, "cekirdek_surucusu görünmeli");

            let (surucu_baslik, surucu_deger) = surucu_satiri(&gpu, &ek, metin(dil)).unwrap();
            assert_eq!(surucu_baslik, metin(dil).gpu_cekirdek_surucusu);
            assert_eq!(surucu_deger, "i915");
        }

        assert!(kendi_surecleri_notu_goster(&gpu, &ek));
        let eslesmis = islemleri_esle(&gpu.islemler, &ek.islemler);
        let sutunlar = islem_sutunlari(&eslesmis, &ek);
        assert!(sutunlar.yuzde);
        assert!(sutunlar.ram);
        assert!(!sutunlar.vram);
        assert!(sutunlar.baslik_goster());
    }

    #[test]
    fn amd_apu_bios_ram_ve_islemci_dahil_guc_etiketleri_iki_dilde_dogru() {
        let gpu = Gpu {
            ad: "AMD Radeon 780M".to_owned(),
            kullanim_yuzde: Some(22),
            vram_toplam: Some(512 * MIB),
            vram_kullanilan: Some(256 * MIB),
            sicaklik_c: Some(49),
            guc_w: Some(21.4),
            islemler: vec![GpuIslem {
                pid: 7,
                ad: "gnome-shell".to_owned(),
                vram: Some(90 * MIB),
            }],
            ..Default::default()
        };
        let ek = GpuEki {
            satici: GpuSatici::Amd,
            paylasimli: true,
            pci: "0000:07:00.0".to_owned(),
            cekirdek_surucusu: Some("amdgpu".to_owned()),
            paylasimli_kullanilan: Some(1_200 * MIB),
            paylasimli_toplam: Some(16 * GIB),
            sicaklik_nokta_c: Some(54),
            guc_cpu_dahil: true,
            islemler: vec![GpuIslemEki {
                pid: 7,
                kullanim_yuzde: Some(10),
                paylasimli_bellek: Some(280 * MIB),
            }],
            ..Default::default()
        };

        for dil in [Dil::Tr, Dil::En] {
            let m = metin(dil);
            let plan = bellek_planla(&gpu, &ek, dil);
            assert!(plan.paylasimli_not_goster);
            let bios = plan.ana_bellek_blok.expect("BIOS ayrılmış RAM bloğu olmalı");
            assert_eq!(bios.baslik, m.gpu_bios_ram_kisa);
            assert!(!bios.baslik.contains("VRAM"));

            let ram = plan.paylasimli_ram_blok.expect("paylaşımlı RAM bloğu olmalı");
            assert_eq!(ram.baslik, m.gpu_ram_kisa);
            assert!(!ram.baslik.contains("VRAM"));

            let kart = plan.bellek_karti.expect("BIOS bellek kartı görünmeli");
            assert_eq!(kart.baslik, m.gpu_kart_bios_ram);
            assert!(!kart.baslik.contains("VRAM"));
            assert!(!kart.grafik_baslik.contains("VRAM"));

            let guc = guc_metni(gpu.guc_w, ek.guc_cpu_dahil, dil).unwrap();
            assert!(!guc.contains('{'));
            if dil == Dil::Tr {
                assert!(guc.contains("işlemci dahil"), "{guc}");
            } else {
                assert!(guc.contains("includes CPU"), "{guc}");
            }
        }

        // Paylaşımlı APU'da işlem tablosunda VRAM sütunu gösterilmez.
        let eslesmis = islemleri_esle(&gpu.islemler, &ek.islemler);
        let sutunlar = islem_sutunlari(&eslesmis, &ek);
        assert!(sutunlar.yuzde);
        assert!(sutunlar.ram);
        assert!(!sutunlar.vram);
    }

    #[test]
    fn uykudaki_kartta_tum_olcum_kartlari_gizlenir() {
        let gpu = Gpu {
            ad: "AMD Radeon RX 6700 XT".to_owned(),
            ..Default::default()
        };
        let ek = GpuEki {
            satici: GpuSatici::Amd,
            uykuda: true,
            pci: "0000:03:00.0".to_owned(),
            cekirdek_surucusu: Some("amdgpu".to_owned()),
            ..Default::default()
        };

        let gor = kart_gorunurlugu(&gpu, &ek, Dil::Tr);
        assert!(gor.uykuda_karti);
        assert!(!gor.diger_birimler_karti);
        assert!(!gor.bellek_karti);
        assert!(!gor.isi_guc_karti);
        assert!(!gor.saat_karti);
        assert!(!gor.pcie_karti);
        assert!(!gor.islemler_karti);
        assert!(!gor.bilgi_karti);
        assert!(!kendi_surecleri_notu_goster(&gpu, &ek));
    }

    #[test]
    fn nvidia_eski_ajan_gorunumu_korunur() {
        let tam = demo_olcum_uret(3, 1_700_000_003_000, DemoKipi::Normal, Dil::Tr);
        let gpu = &tam.satir.ajan.olcum.gpular[0];
        let eski_ek = crate::veri::eski_ajan_gpu_eki();

        let plan = bellek_planla(gpu, &eski_ek, Dil::Tr);
        assert!(!plan.paylasimli_not_goster);
        assert_eq!(plan.ana_bellek_blok.unwrap().baslik, metin(Dil::Tr).gpu_vram_kisa);
        assert!(plan.paylasimli_ram_blok.is_none());
        assert_eq!(plan.bellek_karti.unwrap().baslik, metin(Dil::Tr).gpu_kart_vram);

        let (baslik, deger) = surucu_satiri(gpu, &eski_ek, metin(Dil::Tr)).unwrap();
        assert_eq!(baslik, metin(Dil::Tr).gpu_surucu_surumu);
        assert_eq!(deger, "535.183.01");

        // Yeni ajanla çekirdek sürücüsü de eklenir.
        let (_, deger_yeni) = surucu_satiri(gpu, &tam.gpu_ekleri[0], metin(Dil::Tr)).unwrap();
        assert_eq!(deger_yeni, "535.183.01 (nvidia)");

        // İşlem tablosunda yalnızca VRAM varken başlık satırı çıkmaz.
        let eslesmis = islemleri_esle(&gpu.islemler, &eski_ek.islemler);
        let sutunlar = islem_sutunlari(&eslesmis, &eski_ek);
        assert!(!sutunlar.yuzde);
        assert!(!sutunlar.ram);
        assert!(sutunlar.vram);
        assert!(!sutunlar.baslik_goster());
    }

    #[test]
    fn islem_ekleri_sira_farkli_olsa_da_pid_ile_eslenir() {
        let islemler = vec![
            GpuIslem {
                pid: 100,
                ad: "a".to_owned(),
                vram: Some(50 * MIB),
            },
            GpuIslem {
                pid: 200,
                ad: "b".to_owned(),
                vram: None,
            },
        ];
        let ekler = vec![
            GpuIslemEki {
                pid: 200,
                kullanim_yuzde: Some(33),
                paylasimli_bellek: Some(120 * MIB),
            },
            GpuIslemEki {
                pid: 100,
                kullanim_yuzde: Some(11),
                paylasimli_bellek: None,
            },
        ];

        let sonuc = islemleri_esle(&islemler, &ekler);
        assert_eq!(sonuc.len(), 2);
        assert_eq!(sonuc[0].pid, 100);
        assert_eq!(sonuc[0].kullanim_yuzde, Some(11));
        assert_eq!(sonuc[0].paylasimli_bellek, None);
        assert_eq!(sonuc[1].pid, 200);
        assert_eq!(sonuc[1].kullanim_yuzde, Some(33));
        assert_eq!(sonuc[1].paylasimli_bellek, Some(120 * MIB));
    }

    #[test]
    fn kenar_ozeti_secilen_karti_uykuda_ve_sicakliksiz_durumu_yansitir() {
        use ortak::ayar::GpuSecimi;
        let mut ayar = Ayar::metinden("");

        // Kart yoksa
        let bos = kenar_ozeti_hesapla(&[], &[], &ayar, Dil::Tr);
        assert_eq!(bos.metin, metin(Dil::Tr).durum_yok);
        assert_eq!(bos.durum, None);

        // AMD demo: adım 24'te harici kart (Otomatik seçim) uykuda -> "Uykuda"
        let tam_amd = demo_olcum_uret(24, 1_700_000_024_000, DemoKipi::Amd, Dil::Tr);
        assert!(tam_amd.gpu_ekleri[0].uykuda);
        for dil in [Dil::Tr, Dil::En] {
            let ozet = kenar_ozeti_hesapla(
                &tam_amd.satir.ajan.olcum.gpular,
                &tam_amd.gpu_ekleri,
                &ayar,
                dil,
            );
            assert_eq!(ozet.metin, metin(dil).gpu_uykuda_rozet);
            assert_eq!(ozet.durum, None);
        }

        // Normal demo: NVIDIA + Intel; Intel seçildiğinde sıcaklık yok, yalnız kullanım.
        let tam_norm = demo_olcum_uret(3, 1_700_000_003_000, DemoKipi::Normal, Dil::Tr);
        ayar.gpu_secimi = GpuSecimi::Satici(GpuSatici::Intel);
        let ozet_intel = kenar_ozeti_hesapla(
            &tam_norm.satir.ajan.olcum.gpular,
            &tam_norm.gpu_ekleri,
            &ayar,
            Dil::Tr,
        );
        assert!(ozet_intel.metin.starts_with('%'), "{}", ozet_intel.metin);
        assert!(!ozet_intel.metin.contains("°C"), "{}", ozet_intel.metin);
        assert_eq!(ozet_intel.durum, Some(Durum::Normal));
    }

    #[test]
    fn fan_devir_ve_yeni_metinler_iki_dilde_bos_ve_yer_tutucusuz() {
        for dil in [Dil::Tr, Dil::En] {
            let m = metin(dil);
            let devir = fan_devir_metni(Some(1450), m).unwrap();
            assert!(devir.contains("1450"));
            assert!(!devir.contains('{'));
            assert!(fan_devir_metni(None, m).is_none());

            // Genel sürücü yok metinlerinde artık NVIDIA geçmemeli.
            assert!(!m.gpu_surucu_yok_baslik.contains("NVIDIA"));
            assert!(!m.gpu_surucu_yok_aciklama.contains("NVIDIA"));
        }
    }
}
