//! Sabit boyutlu halka tampon ve tüm bileşenler için geçmiş deposu.
//!
//! Görünmeyen sayfaların ölçümleri de burada birikir; böylece kullanıcı
//! başka bir sayfaya geçtiğinde grafik boş başlamaz.

use std::collections::{HashMap, HashSet, VecDeque};

use ortak::ayar::{Ayar, GpuSecimi};
use ortak::olcum::{AjanSatiri, GpuEki, Olcum, TamSatir};

use crate::bicim::{oran, temiz_negatif_olmayan, temiz_sonlu, temiz_yuzde};
use crate::veri::{gpu_eklerini_esle, gpu_kimligi};

/// Aşırı büyük/bozuk veri yüklerine karşı koruyucu üst sınırlar.
pub const EN_COK_CEKIRDEK: usize = 128;
pub const EN_COK_DISK: usize = 32;
pub const EN_COK_BOLUM: usize = 32;
pub const EN_COK_GPU: usize = 8;
pub const EN_COK_GPU_ISLEM: usize = 64;
pub const EN_COK_AG: usize = 32;

/// Sabit kapasiteli sayısal halka tampon (`None` öğeleri ölçüm boşluğunu gösterir).
#[derive(Debug, Clone)]
pub struct HalkaTampon {
    kapasite: usize,
    veriler: VecDeque<Option<f32>>,
}

impl HalkaTampon {
    pub fn yeni(kapasite: usize) -> Self {
        let gercek_kapasite = kapasite.max(2);
        Self {
            kapasite: gercek_kapasite,
            veriler: VecDeque::with_capacity(gercek_kapasite),
        }
    }

    /// Yeni örnek ekler; sonlu olmayan değerler 0,0 olarak kaydedilir.
    pub fn ekle(&mut self, deger: f32) {
        let temiz = if deger.is_finite() { deger } else { 0.0 };
        if self.veriler.len() >= self.kapasite {
            self.veriler.pop_front();
        }
        self.veriler.push_back(Some(temiz));
    }

    /// Ölçüm alınmayan an (ör. uyuyan ekran kartı) için boşluk ekler; grafikte 0 çizilmez.
    pub fn bosluk_ekle(&mut self) {
        if self.veriler.len() >= self.kapasite {
            self.veriler.pop_front();
        }
        self.veriler.push_back(None);
    }

    pub fn kapasite(&self) -> usize {
        self.kapasite
    }

    pub fn uzunluk(&self) -> usize {
        self.veriler.len()
    }

    pub fn iter_secenek(&self) -> std::collections::vec_deque::Iter<'_, Option<f32>> {
        self.veriler.iter()
    }

    pub fn en_buyuk(&self) -> f32 {
        self.veriler
            .iter()
            .flatten()
            .copied()
            .fold(0.0_f32, |en, v| if v > en { v } else { en })
    }

    pub fn temizle(&mut self) {
        self.veriler.clear();
    }
}

#[derive(Debug, Clone)]
pub struct DiskGecmis {
    pub okuma: HalkaTampon,
    pub yazma: HalkaTampon,
}

impl DiskGecmis {
    fn yeni(kapasite: usize) -> Self {
        Self {
            okuma: HalkaTampon::yeni(kapasite),
            yazma: HalkaTampon::yeni(kapasite),
        }
    }
}

#[derive(Debug, Clone)]
pub struct GpuGecmis {
    pub kullanim: HalkaTampon,
    pub sicaklik: HalkaTampon,
    pub guc: HalkaTampon,
    pub vram_yuzde: HalkaTampon,
}

impl GpuGecmis {
    fn yeni(kapasite: usize) -> Self {
        Self {
            kullanim: HalkaTampon::yeni(kapasite),
            sicaklik: HalkaTampon::yeni(kapasite),
            guc: HalkaTampon::yeni(kapasite),
            vram_yuzde: HalkaTampon::yeni(kapasite),
        }
    }
}

#[derive(Debug, Clone)]
pub struct AgGecmis {
    pub indirme: HalkaTampon,
    pub yukleme: HalkaTampon,
}

impl AgGecmis {
    fn yeni(kapasite: usize) -> Self {
        Self {
            indirme: HalkaTampon::yeni(kapasite),
            yukleme: HalkaTampon::yeni(kapasite),
        }
    }
}

/// Uygulamanın tüm canlı ölçüm geçmişi.
pub struct Gecmis {
    kapasite: usize,
    pub cpu_toplam: HalkaTampon,
    pub cekirdekler: Vec<(u32, HalkaTampon)>,
    pub bellek_yuzde: HalkaTampon,
    pub takas_yuzde: HalkaTampon,
    pub disk_toplam_hiz: HalkaTampon,
    pub diskler: Vec<(String, DiskGecmis)>,
    pub gpular: HashMap<String, GpuGecmis>,
    gpu_sirasi: Vec<String>,
    gpu_ekleri_son: Vec<GpuEki>,
    secili_gpu_kimligi: Option<String>,
    pub ag_toplam_hiz: HalkaTampon,
    pub aglar: HashMap<String, AgGecmis>,
}

impl Gecmis {
    pub fn ayardan(ayar: &Ayar) -> Self {
        let aralik_ms = ayar.yenileme_ms.max(250);
        let kapasite = ((ayar.gecmis_sn.saturating_mul(1000)) / aralik_ms).clamp(10, 7200) as usize;
        Self::kapasiteyle(kapasite)
    }

    pub fn kapasiteyle(kapasite: usize) -> Self {
        Self {
            kapasite: kapasite.max(2),
            cpu_toplam: HalkaTampon::yeni(kapasite),
            cekirdekler: Vec::new(),
            bellek_yuzde: HalkaTampon::yeni(kapasite),
            takas_yuzde: HalkaTampon::yeni(kapasite),
            disk_toplam_hiz: HalkaTampon::yeni(kapasite),
            diskler: Vec::new(),
            gpular: HashMap::new(),
            gpu_sirasi: Vec::new(),
            gpu_ekleri_son: Vec::new(),
            secili_gpu_kimligi: None,
            ag_toplam_hiz: HalkaTampon::yeni(kapasite),
            aglar: HashMap::new(),
        }
    }

    /// Tam ajan satırını (`Olcum` + `gpu_ekleri` + ağ arayüzleri) halka tamponlara kaydeder.
    pub fn kaydet_tam_satir(&mut self, tam: &TamSatir, gpu_secimi: GpuSecimi) {
        self.kaydet_olcum_eklerle(&tam.satir.ajan.olcum, &tam.gpu_ekleri, gpu_secimi);
        self.kaydet_ag(&tam.satir);
    }

    /// Ayar değiştiğinde seçili GPU kimliğini son bilinen kart listesine göre günceller.
    pub fn secili_gpu_guncelle(&mut self, gpu_secimi: GpuSecimi) {
        if self.gpu_sirasi.is_empty() {
            self.secili_gpu_kimligi = None;
        } else {
            let indeks = gpu_secimi.sec(&self.gpu_ekleri_son);
            self.secili_gpu_kimligi = self
                .gpu_sirasi
                .get(indeks)
                .or_else(|| self.gpu_sirasi.first())
                .cloned();
        }
    }

    /// Ajan satırını (`Olcum` + ağ arayüzleri) halka tamponlara kaydeder.
    #[cfg(test)]
    pub fn kaydet_satir(&mut self, satir: &AjanSatiri) {
        self.kaydet(&satir.ajan.olcum);
        self.kaydet_ag(satir);
    }

    fn kaydet_ag(&mut self, satir: &AjanSatiri) {
        let adet = satir.ag.len().min(EN_COK_AG);
        let aktif_adlar: HashSet<&str> = satir.ag[..adet].iter().map(|a| a.ad.as_str()).collect();
        // Giden arayüzlerin geçmişi silinir; yeni gelen başka arayüze asla yapışmaz.
        self.aglar.retain(|ad, _| aktif_adlar.contains(ad.as_str()));

        let kapasite = self.kapasite;
        for a in &satir.ag[..adet] {
            let girdi = self
                .aglar
                .entry(a.ad.clone())
                .or_insert_with(|| AgGecmis::yeni(kapasite));
            // Hız None ise 0 uydurulmaz; yalnızca gerçek ölçümler tampona girer.
            if let Some(i) = a.indirme_bayt_sn {
                girdi.indirme.ekle(i as f32);
            }
            if let Some(y) = a.yukleme_bayt_sn {
                girdi.yukleme.ekle(y as f32);
            }
        }

        if let Some((i, y)) = satir.ag_toplami() {
            self.ag_toplam_hiz.ekle(i.saturating_add(y) as f32);
        }
    }

    /// Yeni ölçümü bütün bileşenlerin halka tamponlarına kaydeder.
    #[cfg(test)]
    pub fn kaydet(&mut self, olcum: &Olcum) {
        self.kaydet_olcum_eklerle(olcum, &[], GpuSecimi::Otomatik);
    }

    fn kaydet_olcum_eklerle(
        &mut self,
        olcum: &Olcum,
        ham_ekler: &[GpuEki],
        gpu_secimi: GpuSecimi,
    ) {
        self.cpu_toplam.ekle(temiz_yuzde(olcum.cpu.kullanim_yuzde));

        // Çekirdekler
        let cekirdek_sayisi = olcum.cpu.cekirdekler.len().min(EN_COK_CEKIRDEK);
        let yeni_cekirdek_kimlikleri: Vec<u32> = olcum.cpu.cekirdekler[..cekirdek_sayisi]
            .iter()
            .map(|c| c.no)
            .collect();
        let cekirdek_degisti = self.cekirdekler.len() != yeni_cekirdek_kimlikleri.len()
            || self
                .cekirdekler
                .iter()
                .zip(&yeni_cekirdek_kimlikleri)
                .any(|((eski, _), yeni)| eski != yeni);
        if cekirdek_degisti {
            self.cekirdekler = yeni_cekirdek_kimlikleri
                .into_iter()
                .map(|no| (no, HalkaTampon::yeni(self.kapasite)))
                .collect();
        }
        for ((_, tampon), cekirdek) in self
            .cekirdekler
            .iter_mut()
            .zip(&olcum.cpu.cekirdekler[..cekirdek_sayisi])
        {
            tampon.ekle(temiz_yuzde(cekirdek.kullanim_yuzde));
        }

        // Bellek ve takas
        let ram_yuzde = (oran(olcum.bellek.kullanilan, olcum.bellek.toplam) * 100.0) as f32;
        self.bellek_yuzde.ekle(ram_yuzde);

        let takas_yuzde =
            (oran(olcum.bellek.takas_kullanilan, olcum.bellek.takas_toplam) * 100.0) as f32;
        self.takas_yuzde.ekle(takas_yuzde);

        // Diskler
        let disk_sayisi = olcum.diskler.len().min(EN_COK_DISK);
        let yeni_disk_adlari: Vec<String> = olcum.diskler[..disk_sayisi]
            .iter()
            .map(|d| d.ad.clone())
            .collect();
        let disk_degisti = self.diskler.len() != yeni_disk_adlari.len()
            || self
                .diskler
                .iter()
                .zip(&yeni_disk_adlari)
                .any(|((eski, _), yeni)| eski != yeni);
        if disk_degisti {
            self.diskler = yeni_disk_adlari
                .into_iter()
                .map(|ad| (ad, DiskGecmis::yeni(self.kapasite)))
                .collect();
        }
        let mut toplam_disk_hiz: u64 = 0;
        for ((_, dg), disk) in self
            .diskler
            .iter_mut()
            .zip(&olcum.diskler[..disk_sayisi])
        {
            dg.okuma.ekle(disk.okuma_bayt_sn as f32);
            dg.yazma.ekle(disk.yazma_bayt_sn as f32);
            toplam_disk_hiz = toplam_disk_hiz
                .saturating_add(disk.okuma_bayt_sn)
                .saturating_add(disk.yazma_bayt_sn);
        }
        self.disk_toplam_hiz.ekle(toplam_disk_hiz as f32);

        // GPU'lar (kimliğe göre saklanır; kart gelip gidince grafikler karışmaz)
        let gpu_sayisi = olcum.gpular.len().min(EN_COK_GPU);
        let gpular_dilim = &olcum.gpular[..gpu_sayisi];
        let ekler = gpu_eklerini_esle(gpular_dilim, ham_ekler);
        let yeni_kimlikler: Vec<String> = gpular_dilim
            .iter()
            .zip(&ekler)
            .enumerate()
            .map(|(i, (g, e))| gpu_kimligi(i, g, e))
            .collect();
        let aktif_kimlikler: HashSet<&str> = yeni_kimlikler.iter().map(String::as_str).collect();
        self.gpular
            .retain(|kimlik, _| aktif_kimlikler.contains(kimlik.as_str()));
        self.gpu_sirasi = yeni_kimlikler;
        self.gpu_ekleri_son = ekler;
        self.secili_gpu_guncelle(gpu_secimi);

        let kapasite = self.kapasite;
        for (kimlik, (gpu, ek)) in self
            .gpu_sirasi
            .iter()
            .zip(gpular_dilim.iter().zip(&self.gpu_ekleri_son))
        {
            let gg = self
                .gpular
                .entry(kimlik.clone())
                .or_insert_with(|| GpuGecmis::yeni(kapasite));
            // Uyku ölçüm boşluğudur; sıfır çizilmez.
            if ek.uykuda {
                gg.kullanim.bosluk_ekle();
                gg.sicaklik.bosluk_ekle();
                gg.guc.bosluk_ekle();
                gg.vram_yuzde.bosluk_ekle();
                continue;
            }
            match gpu.kullanim_yuzde {
                Some(v) => gg.kullanim.ekle((v as f32).min(100.0)),
                None => gg.kullanim.bosluk_ekle(),
            }
            match gpu.sicaklik_c.and_then(|s| temiz_sonlu(s as f32)) {
                Some(v) => gg.sicaklik.ekle(v),
                None => gg.sicaklik.bosluk_ekle(),
            }
            match gpu.guc_w.and_then(temiz_negatif_olmayan) {
                Some(w) => gg.guc.ekle(w),
                None => gg.guc.bosluk_ekle(),
            }
            let bellek_yuzde = match (gpu.vram_kullanilan, gpu.vram_toplam) {
                (Some(k), Some(t)) if t > 0 => Some((oran(k, t) * 100.0) as f32),
                _ if ek.paylasimli => match (ek.paylasimli_kullanilan, ek.paylasimli_toplam) {
                    (Some(k), Some(t)) if t > 0 => Some((oran(k, t) * 100.0) as f32),
                    _ => None,
                },
                _ => None,
            };
            match bellek_yuzde {
                Some(y) => gg.vram_yuzde.ekle(y),
                None => gg.vram_yuzde.bosluk_ekle(),
            }
        }
    }

    pub fn temizle(&mut self) {
        self.cpu_toplam.temizle();
        self.cekirdekler.clear();
        self.bellek_yuzde.temizle();
        self.takas_yuzde.temizle();
        self.disk_toplam_hiz.temizle();
        self.diskler.clear();
        self.gpular.clear();
        self.gpu_sirasi.clear();
        self.gpu_ekleri_son.clear();
        self.secili_gpu_kimligi = None;
        self.ag_toplam_hiz.temizle();
        self.aglar.clear();
    }

    pub fn cekirdek_tamponu(&self, indeks: usize) -> Option<&HalkaTampon> {
        self.cekirdekler.get(indeks).map(|(_, t)| t)
    }

    pub fn disk_gecmisi(&self, indeks: usize) -> Option<&DiskGecmis> {
        self.diskler.get(indeks).map(|(_, d)| d)
    }

    pub fn gpu_gecmisi_secili(&self) -> Option<&GpuGecmis> {
        self.secili_gpu_kimligi
            .as_deref()
            .and_then(|k| self.gpular.get(k))
            .or_else(|| self.gpu_sirasi.first().and_then(|k| self.gpular.get(k)))
    }

    pub fn gpu_gecmisi_kimlikle(&self, kimlik: &str) -> Option<&GpuGecmis> {
        self.gpular.get(kimlik)
    }

    pub fn ag_gecmisi(&self, ad: &str) -> Option<&AgGecmis> {
        self.aglar.get(ad)
    }
}

#[cfg(test)]
mod testler {
    use super::*;
    use ortak::olcum::{Bellek, Cekirdek, Cpu, Disk, Gpu};

    #[test]
    fn halka_tampon_kapasite_nan_ve_bosluk() {
        let mut h = HalkaTampon::yeni(4);
        h.ekle(10.0);
        h.ekle(f32::NAN);
        h.bosluk_ekle();
        h.ekle(30.0);
        h.ekle(40.0);
        let liste: Vec<Option<f32>> = h.iter_secenek().copied().collect();
        assert_eq!(liste, vec![Some(0.0), None, Some(30.0), Some(40.0)]);
        assert_eq!(h.uzunluk(), 4);
        assert_eq!(h.en_buyuk(), 40.0);
    }

    #[test]
    fn ag_arayuzu_degisince_gecmis_karismaz_ve_none_sifir_uydurmaz() {
        use ortak::olcum::{AgArayuzu, AgTuru};

        let mut g = Gecmis::kapasiteyle(8);
        let s1 = AjanSatiri {
            ag: vec![
                AgArayuzu {
                    ad: "wlp3s0".to_owned(),
                    tur: AgTuru::Kablosuz,
                    indirme_bayt_sn: Some(1_000),
                    yukleme_bayt_sn: Some(200),
                },
                AgArayuzu {
                    ad: "enp4s0".to_owned(),
                    tur: AgTuru::Kablolu,
                    indirme_bayt_sn: None,
                    yukleme_bayt_sn: None,
                },
            ],
            ..Default::default()
        };
        g.kaydet_satir(&s1);
        assert_eq!(g.ag_gecmisi("wlp3s0").unwrap().indirme.uzunluk(), 1);
        // None hızda 0 uydurulmaz.
        assert_eq!(g.ag_gecmisi("enp4s0").unwrap().indirme.uzunluk(), 0);

        // enp4s0 çıkarılıp yerine usb0 geldiğinde enp4s0 silinir, usb0 temiz başlar, wlp3s0 korunur.
        let s2 = AjanSatiri {
            ag: vec![
                AgArayuzu {
                    ad: "usb0".to_owned(),
                    tur: AgTuru::Kablolu,
                    indirme_bayt_sn: Some(5_000),
                    yukleme_bayt_sn: Some(500),
                },
                AgArayuzu {
                    ad: "wlp3s0".to_owned(),
                    tur: AgTuru::Kablosuz,
                    indirme_bayt_sn: Some(2_000),
                    yukleme_bayt_sn: Some(400),
                },
            ],
            ..Default::default()
        };
        g.kaydet_satir(&s2);
        assert!(g.ag_gecmisi("enp4s0").is_none());
        let wifi: Vec<Option<f32>> = g
            .ag_gecmisi("wlp3s0")
            .unwrap()
            .indirme
            .iter_secenek()
            .copied()
            .collect();
        let usb: Vec<Option<f32>> = g
            .ag_gecmisi("usb0")
            .unwrap()
            .indirme
            .iter_secenek()
            .copied()
            .collect();
        assert_eq!(wifi, vec![Some(1_000.0), Some(2_000.0)]);
        assert_eq!(usb, vec![Some(5_000.0)]);
    }

    #[test]
    fn gecmis_tum_bilesenleri_kaydeder_ve_temizler() {
        let mut g = Gecmis::kapasiteyle(4);
        let olcum = Olcum {
            zaman_ms: 1000,
            cpu: Cpu {
                kullanim_yuzde: 55.0,
                cekirdekler: vec![
                    Cekirdek {
                        no: 0,
                        kullanim_yuzde: 40.0,
                        ..Default::default()
                    },
                    Cekirdek {
                        no: 1,
                        kullanim_yuzde: 70.0,
                        ..Default::default()
                    },
                ],
                ..Default::default()
            },
            bellek: Bellek {
                toplam: 1000,
                kullanilan: 250,
                ..Default::default()
            },
            diskler: vec![Disk {
                ad: "nvme0n1".to_owned(),
                okuma_bayt_sn: 500,
                yazma_bayt_sn: 300,
                ..Default::default()
            }],
            gpular: vec![Gpu {
                ad: "Test GPU".to_owned(),
                kullanim_yuzde: Some(60),
                sicaklik_c: Some(65),
                guc_w: Some(120.0),
                vram_toplam: Some(8000),
                vram_kullanilan: Some(2000),
                ..Default::default()
            }],
        };

        g.kaydet(&olcum);
        assert_eq!(g.cpu_toplam.uzunluk(), 1);
        assert_eq!(g.cekirdekler.len(), 2);
        assert_eq!(g.bellek_yuzde.en_buyuk(), 25.0);
        assert_eq!(g.disk_toplam_hiz.en_buyuk(), 800.0);
        assert_eq!(g.gpu_gecmisi_secili().unwrap().vram_yuzde.en_buyuk(), 25.0);

        g.temizle();
        assert_eq!(g.cpu_toplam.uzunluk(), 0);
        assert!(g.cekirdekler.is_empty());
        assert!(g.diskler.is_empty());
        assert!(g.gpular.is_empty());
    }

    #[test]
    fn gpu_pci_kimligi_kart_sira_degisince_gecmisi_karistirmaz_ve_uykuda_sifir_yazmaz() {
        use ortak::olcum::{AjanOlcumu, GpuSatici};

        let mut g = Gecmis::kapasiteyle(8);
        let mut s1 = TamSatir::default();
        s1.satir.ajan = AjanOlcumu {
            olcum: Olcum {
                gpular: vec![
                    Gpu {
                        ad: "AMD RX".to_owned(),
                        kullanim_yuzde: Some(70),
                        sicaklik_c: Some(68),
                        ..Default::default()
                    },
                    Gpu {
                        ad: "Intel UHD".to_owned(),
                        kullanim_yuzde: Some(15),
                        ..Default::default()
                    },
                ],
                ..Default::default()
            },
            ..Default::default()
        };
        s1.gpu_ekleri = vec![
            GpuEki {
                satici: GpuSatici::Amd,
                pci: "0000:03:00.0".to_owned(),
                ..Default::default()
            },
            GpuEki {
                satici: GpuSatici::Intel,
                paylasimli: true,
                pci: "0000:00:02.0".to_owned(),
                ..Default::default()
            },
        ];
        g.kaydet_tam_satir(&s1, GpuSecimi::Otomatik);

        // Sıra değişsin ve AMD uykuya geçsin.
        let mut s2 = TamSatir::default();
        s2.satir.ajan = AjanOlcumu {
            olcum: Olcum {
                gpular: vec![
                    Gpu {
                        ad: "Intel UHD".to_owned(),
                        kullanim_yuzde: Some(25),
                        ..Default::default()
                    },
                    Gpu {
                        ad: "AMD RX".to_owned(),
                        ..Default::default()
                    },
                ],
                ..Default::default()
            },
            ..Default::default()
        };
        s2.gpu_ekleri = vec![
            GpuEki {
                satici: GpuSatici::Intel,
                paylasimli: true,
                pci: "0000:00:02.0".to_owned(),
                ..Default::default()
            },
            GpuEki {
                satici: GpuSatici::Amd,
                uykuda: true,
                pci: "0000:03:00.0".to_owned(),
                ..Default::default()
            },
        ];
        g.kaydet_tam_satir(&s2, GpuSecimi::Otomatik);

        let intel: Vec<Option<f32>> = g
            .gpu_gecmisi_kimlikle("0000:00:02.0")
            .unwrap()
            .kullanim
            .iter_secenek()
            .copied()
            .collect();
        let amd: Vec<Option<f32>> = g
            .gpu_gecmisi_kimlikle("0000:03:00.0")
            .unwrap()
            .kullanim
            .iter_secenek()
            .copied()
            .collect();
        assert_eq!(intel, vec![Some(15.0), Some(25.0)]);
        // Uyuyan kartta 0 değil ölçüm boşluğu (None) kaydedilir.
        assert_eq!(amd, vec![Some(70.0), None]);

        // Seçili kart Intel yapılınca gpu_gecmisi_secili Intel'i verir.
        g.secili_gpu_guncelle(GpuSecimi::Satici(GpuSatici::Intel));
        assert_eq!(g.gpu_gecmisi_secili().unwrap().kullanim.en_buyuk(), 25.0);
    }
}
