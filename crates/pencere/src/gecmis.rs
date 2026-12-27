//! Sabit boyutlu halka tampon ve tüm bileşenler için geçmiş deposu.
//!
//! Görünmeyen sayfaların ölçümleri de burada birikir; böylece kullanıcı
//! başka bir sayfaya geçtiğinde grafik boş başlamaz.

use std::collections::{HashMap, HashSet, VecDeque};

use ortak::ayar::Ayar;
use ortak::olcum::{AjanSatiri, Olcum};

use crate::bicim::{oran, temiz_negatif_olmayan, temiz_sonlu, temiz_yuzde};

/// Aşırı büyük/bozuk veri yüklerine karşı koruyucu üst sınırlar.
pub const EN_COK_CEKIRDEK: usize = 128;
pub const EN_COK_DISK: usize = 32;
pub const EN_COK_BOLUM: usize = 32;
pub const EN_COK_GPU: usize = 8;
pub const EN_COK_GPU_ISLEM: usize = 64;
pub const EN_COK_AG: usize = 32;

/// Sabit kapasiteli sayısal halka tampon.
#[derive(Debug, Clone)]
pub struct HalkaTampon {
    kapasite: usize,
    veriler: VecDeque<f32>,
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
        self.veriler.push_back(temiz);
    }

    pub fn kapasite(&self) -> usize {
        self.kapasite
    }

    pub fn uzunluk(&self) -> usize {
        self.veriler.len()
    }

    pub fn iter(&self) -> std::collections::vec_deque::Iter<'_, f32> {
        self.veriler.iter()
    }

    pub fn en_buyuk(&self) -> f32 {
        self.veriler
            .iter()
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
    pub gpular: Vec<(String, GpuGecmis)>,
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
            gpular: Vec::new(),
            ag_toplam_hiz: HalkaTampon::yeni(kapasite),
            aglar: HashMap::new(),
        }
    }

    /// Ajan satırını (`Olcum` + ağ arayüzleri) halka tamponlara kaydeder.
    pub fn kaydet_satir(&mut self, satir: &AjanSatiri) {
        self.kaydet(&satir.ajan.olcum);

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
    pub fn kaydet(&mut self, olcum: &Olcum) {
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

        // GPU'lar
        let gpu_sayisi = olcum.gpular.len().min(EN_COK_GPU);
        let yeni_gpu_adlari: Vec<String> = olcum.gpular[..gpu_sayisi]
            .iter()
            .enumerate()
            .map(|(i, g)| format!("{i}:{}", g.ad))
            .collect();
        let gpu_degisti = self.gpular.len() != yeni_gpu_adlari.len()
            || self
                .gpular
                .iter()
                .zip(&yeni_gpu_adlari)
                .any(|((eski, _), yeni)| eski != yeni);
        if gpu_degisti {
            self.gpular = yeni_gpu_adlari
                .into_iter()
                .map(|ad| (ad, GpuGecmis::yeni(self.kapasite)))
                .collect();
        }
        for ((_, gg), gpu) in self.gpular.iter_mut().zip(&olcum.gpular[..gpu_sayisi]) {
            gg.kullanim
                .ekle(gpu.kullanim_yuzde.map(|v| (v as f32).min(100.0)).unwrap_or(0.0));
            gg.sicaklik
                .ekle(gpu.sicaklik_c.and_then(|v| temiz_sonlu(v as f32)).unwrap_or(0.0));
            gg.guc
                .ekle(gpu.guc_w.and_then(temiz_negatif_olmayan).unwrap_or(0.0));
            let vram_y = match (gpu.vram_kullanilan, gpu.vram_toplam) {
                (Some(k), Some(t)) => (oran(k, t) * 100.0) as f32,
                _ => 0.0,
            };
            gg.vram_yuzde.ekle(vram_y);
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
        self.ag_toplam_hiz.temizle();
        self.aglar.clear();
    }

    pub fn cekirdek_tamponu(&self, indeks: usize) -> Option<&HalkaTampon> {
        self.cekirdekler.get(indeks).map(|(_, t)| t)
    }

    pub fn disk_gecmisi(&self, indeks: usize) -> Option<&DiskGecmis> {
        self.diskler.get(indeks).map(|(_, d)| d)
    }

    pub fn gpu_gecmisi(&self, indeks: usize) -> Option<&GpuGecmis> {
        self.gpular.get(indeks).map(|(_, g)| g)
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
    fn halka_tampon_kapasite_ve_nan() {
        let mut h = HalkaTampon::yeni(3);
        h.ekle(10.0);
        h.ekle(f32::NAN);
        h.ekle(30.0);
        h.ekle(40.0);
        let liste: Vec<f32> = h.iter().copied().collect();
        assert_eq!(liste, vec![0.0, 30.0, 40.0]);
        assert_eq!(h.uzunluk(), 3);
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
        let wifi: Vec<f32> = g.ag_gecmisi("wlp3s0").unwrap().indirme.iter().copied().collect();
        let usb: Vec<f32> = g.ag_gecmisi("usb0").unwrap().indirme.iter().copied().collect();
        assert_eq!(wifi, vec![1_000.0, 2_000.0]);
        assert_eq!(usb, vec![5_000.0]);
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
        assert_eq!(g.gpu_gecmisi(0).unwrap().vram_yuzde.en_buyuk(), 25.0);

        g.temizle();
        assert_eq!(g.cpu_toplam.uzunluk(), 0);
        assert!(g.cekirdekler.is_empty());
        assert!(g.diskler.is_empty());
        assert!(g.gpular.is_empty());
    }
}
