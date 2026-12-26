//! MangoHud CSV biçimi. Kaynak koddan doğrulandı (`src/logging.cpp`, `src/overlay.cpp`):
//!
//! ```text
//! os,cpu,gpu,ram,kernel,driver,cpuscheduler
//! <sistem bilgisi>
//! fps,frametime,cpu_load,...,elapsed
//! <örnekler>
//! ```
//!
//! | Sürüm | Sütun farkı | `frametime` | `fps` | Yazma |
//! |---|---|---|---|---|
//! | 0.6.5 - 0.6.8 | 12 sütun | tam sayı, mikrosaniye | 0.6.5 ve 0.6.6'da örnekleme süresinin ortalaması | kayıt bitince |
//! | 0.6.9 | aynı 12 sütun | ondalıklı, milisaniye | 1000 / frametime | her örnekte |
//! | 0.7.0 - 0.7.2 | + `swap_used`, `process_rss` | aynı | aynı | aynı |
//! | 0.8.1 | + `cpu_power` (araya girer) | aynı | aynı | aynı |
//! | 0.8.4 | + `cpu_mhz` | aynı | aynı | aynı |
//!
//! `elapsed` her sürümde kaydın başından beri geçen nanosaniyedir. `log_versioning` açıksa başa sürüm ve
//! ayraç satırları eklenir. 0.6.8 ile 0.6.9'un başlığı aynı, birimi farklıdır; bu yüzden birim
//! `fps * frametime` çarpımından anlaşılır: milisaniyede 1000, mikrosaniyede 1.000.000 dolayındadır.

/// Bundan uzun kare süresi ölçüm sayılmaz.
const EN_UZUN_KARE_MS: f64 = 600_000.0;
/// Bir mikrosaniye: eski sürümlerin yazabildiği en küçük değer. Altı sonsuz FPS'e gider.
const EN_KISA_KARE_MS: f64 = 0.001;
/// Kare, kayıt başlamadan en çok bu kadar önce başlamış olabilir. MangoHud ilk karede `last_present_time`
/// sıfır olduğundan bilgisayarın açık kalma süresini yazar (`update_hud_info`); o hep daha uzundur.
const KAYIT_ONCESI_PAY_MS: f64 = 1000.0;
/// `elapsed` bir satırda bundan çok ilerlerse sonraki satırın da doğrulaması beklenir.
const EN_UZUN_ARA_NS: u64 = 600_000_000_000;
/// 1000 ile 1.000.000'un geometrik ortası.
const BIRIM_SINIRI: f64 = 31_623.0;
const EN_COK_SUTUN: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ornek {
    /// Kaydın başından bu örneğe kadar geçen süre.
    pub gecen_ns: u64,
    pub kare_ms: f64,
}

impl Ornek {
    /// Bu karenin anlık FPS'i.
    pub fn fps(&self) -> f64 {
        1000.0 / self.kare_ms
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Satir {
    /// Örnek sütunlarının başlığı. Dosyada ikinci kez çıkarsa yeni bir kayıt başlamıştır.
    Baslik,
    Ornek(Ornek),
    /// Sistem bilgisi, bozuk ya da yarım satır.
    Atlandi,
}

#[derive(Debug, Clone, Copy)]
struct Sutunlar {
    fps: usize,
    kare: usize,
    gecen: usize,
    adet: usize,
}

/// Satırları sırayla alan çözücü.
#[derive(Debug, Clone, Default)]
pub struct Cozucu {
    sutunlar: Option<Sutunlar>,
    /// Artı: mikrosaniye diyen satırlar, eksi: milisaniye diyenler.
    birim_oyu: i64,
    son_ns: u64,
    /// Fazla ileri atlayan son `elapsed`; sonraki satır da oradaysa gerçektir.
    aday_ns: Option<u64>,
    atlanan: u64,
}

impl Cozucu {
    /// Başlıktan sonra atlanan bozuk satır sayısı.
    pub fn atlanan(&self) -> u64 {
        self.atlanan
    }

    /// Satır sonu olmadan bir satır.
    pub fn satir(&mut self, ham: &[u8]) -> Satir {
        let metin = std::str::from_utf8(ham).map(str::trim).unwrap_or("");
        if let Some(s) = baslik(metin) {
            *self = Cozucu { sutunlar: Some(s), ..Default::default() };
            return Satir::Baslik;
        }
        let Some(s) = self.sutunlar else { return Satir::Atlandi };
        match self.ornek(metin, s) {
            Some(o) => Satir::Ornek(o),
            None => {
                self.atlanan += 1;
                Satir::Atlandi
            }
        }
    }

    /// Alan sayısı başlıkla aynı olmalı. Oyun ondalık virgüllü yerel ayar kullanıyorsa sayılar
    /// bölünür ve alan sayısı artar; yanlış okumak yerine satır atlanır.
    fn ornek(&mut self, metin: &str, s: Sutunlar) -> Option<Ornek> {
        let (mut fps, mut kare, mut gecen, mut adet) = (None, None, None, 0);
        for (i, alan) in metin.split(',').enumerate() {
            adet = i + 1;
            if adet > s.adet {
                return None;
            }
            if i == s.fps {
                fps = alan.trim().parse::<f64>().ok();
            } else if i == s.kare {
                kare = alan.trim().parse::<f64>().ok();
            } else if i == s.gecen {
                gecen = alan.trim().parse::<u64>().ok();
            }
        }
        let (kare, gecen_ns) = (kare.filter(|k| k.is_finite() && *k > 0.0)?, gecen?);
        if adet != s.adet {
            return None;
        }
        // FPS okunamasa da kare süresi geçerli olabilir; yalnız birim oyu verilmez. Sıfır, ortalaması henüz
        // hesaplanmamış eski sürümdür: 0.6.9'dan beri fps = 1000 / frametime olduğundan sıfır çıkmaz.
        if let Some(f) = fps.filter(|f| f.is_finite() && *f >= 0.0) {
            self.birim_oyu += if f == 0.0 || f * kare > BIRIM_SINIRI { 1 } else { -1 };
        }
        let kare_ms = if self.birim_oyu > 0 { kare / 1000.0 } else { kare };
        let en_uzun = EN_UZUN_KARE_MS.min(gecen_ns as f64 / 1e6 + KAYIT_ONCESI_PAY_MS);
        if !(EN_KISA_KARE_MS..=en_uzun).contains(&kare_ms) || !self.zaman_uygun(gecen_ns) {
            return None;
        }
        Some(Ornek { gecen_ns, kare_ms })
    }

    fn zaman_uygun(&mut self, ns: u64) -> bool {
        let aday = self.aday_ns.take();
        if ns < self.son_ns {
            return false;
        }
        let yakin = |once: u64| ns >= once && ns - once <= EN_UZUN_ARA_NS;
        if !yakin(self.son_ns) && !aday.is_some_and(yakin) {
            self.aday_ns = Some(ns);
            return false;
        }
        self.son_ns = ns;
        true
    }
}

fn baslik(metin: &str) -> Option<Sutunlar> {
    if !metin.contains("frametime") {
        return None;
    }
    let adlar: Vec<&str> = metin.split(',').take(EN_COK_SUTUN + 1).map(str::trim).collect();
    let yer = |ad: &str| adlar.iter().position(|a| *a == ad);
    let s = Sutunlar { fps: yer("fps")?, kare: yer("frametime")?, gecen: yer("elapsed")?, adet: adlar.len() };
    (s.adet <= EN_COK_SUTUN).then_some(s)
}

#[cfg(test)]
mod testler {
    use super::*;
    use crate::deneme::*;

    fn coz(metin: &str) -> (Vec<Ornek>, Cozucu) {
        let mut c = Cozucu::default();
        let mut v = Vec::new();
        for s in metin.lines() {
            if let Satir::Ornek(o) = c.satir(s.as_bytes()) {
                v.push(o);
            }
        }
        (v, c)
    }

    #[test]
    fn butun_surumler_ayni_sonucu_verir() {
        for surum in SURUMLER {
            let (v, c) = coz(&kayit(surum, &[16.0, 17.0, 50.0]));
            assert_eq!(c.atlanan(), 0, "{surum:?}");
            assert_eq!(v.iter().map(|o| o.kare_ms).collect::<Vec<_>>(), [16.0, 17.0, 50.0], "{surum:?}");
            assert_eq!(v[2].gecen_ns, 83_000_000, "{surum:?}");
            assert_eq!(v[2].fps(), 20.0);
        }
    }

    #[test]
    fn surum_basligi_acikken_de_okunur() {
        let metin = format!(
            "v1\nv0.8.1\n---------------------SYSTEM INFO---------------------\n{}",
            kayit(Surum::V081, &[10.0]).replace("\nfps,", "\n--------------------FRAME METRICS--------------------\nfps,")
        );
        assert_eq!(coz(&metin).0.len(), 1);
    }

    #[test]
    fn sutun_sirasi_onemsiz() {
        let (v, _) = coz("elapsed,yeni,frametime,fps\n5000000,x,5,200\n");
        assert_eq!(v, [Ornek { gecen_ns: 5_000_000, kare_ms: 5.0 }]);
    }

    #[test]
    fn bozuk_satirlar_atlanir() {
        let (v, c) = coz(
            "fps,frametime,elapsed\n100,10,10\nnan,nan,20\n100,-10,30\n100,inf,40\n100,1e300,50\n100,0,60\n\
             100,10\n100,10,70,1\n59,9,16,7,80\n\n100,10,-5\n100,10,99999999999999999999999\ninf,10,90\n100,10,50\n100,10,100\n",
        );
        assert_eq!(v.iter().map(|o| o.gecen_ns).collect::<Vec<_>>(), [10, 90, 100]);
        assert_eq!(c.atlanan(), 12);
    }

    #[test]
    fn dev_kare_atlanir_birim_degismez() {
        // İlk kare: bilgisayarın 5 saatlik açık kalma süresi.
        let (v, _) = coz("fps,frametime,elapsed\n5.5e-05,1.8e+07,1000\n100,10,2000\n");
        assert_eq!(v, [Ornek { gecen_ns: 2000, kare_ms: 10.0 }]);
    }

    #[test]
    fn yeni_acilmis_bilgisayarda_acik_kalma_suresi_kare_sayilmaz() {
        // Bilgisayar 90 saniyedir açık; ikinci satırda kayıt kare sürerken başlamış.
        let (v, c) = coz("fps,frametime,elapsed\n0.0111,90000,2000000\n20,50,10000000\n2,500,510000000\n");
        assert_eq!(v.iter().map(|o| o.kare_ms).collect::<Vec<_>>(), [50.0, 500.0]);
        assert_eq!(c.atlanan(), 1);
    }

    #[test]
    fn asiri_kucuk_kare_atlanir() {
        let (v, _) = coz("fps,frametime,elapsed\n1,1e-320,10\n1,0.0009,20\n1000000,0.001,30\n");
        assert_eq!(v.iter().map(|o| o.gecen_ns).collect::<Vec<_>>(), [30]);
        assert!(v[0].fps().is_finite());
        // Eski sürümün en küçük değeri: 1 mikrosaniye.
        assert_eq!(coz("fps,frametime,elapsed\n60,16667,10\n60,1,20\n").0.len(), 2);
    }

    #[test]
    fn eski_surumde_ilk_fps_sifir_olsa_da_birim_dogru() {
        let (v, _) = coz("fps,frametime,elapsed\n0,16666,1000\n60,16667,2000\n");
        assert_eq!(v.iter().map(|o| o.kare_ms).collect::<Vec<_>>(), [16.666, 16.667]);
    }

    #[test]
    fn tek_bozuk_zaman_gerisini_dusurmez_gercek_bosluk_kabul_edilir() {
        let bas = "fps,frametime,elapsed\n100,10,1000\n";
        assert_eq!(coz(&format!("{bas}100,10,9000000000000000\n100,10,2000\n")).0.len(), 2);
        let ileri = "100,10,9000000000000000\n100,10,9000000010000000\n100,10,9000000020000000\n";
        assert_eq!(coz(&format!("{bas}{ileri}")).0.len(), 3);
    }

    #[test]
    fn ikinci_baslik_yeni_kayit() {
        let mut c = Cozucu::default();
        assert_eq!(c.satir(b"100,10,5"), Satir::Atlandi);
        assert_eq!(c.satir(b"fps,frametime,elapsed\r"), Satir::Baslik);
        assert!(matches!(c.satir(b"100,10,500\r"), Satir::Ornek(_)));
        assert_eq!(c.satir(b"fps,frametime,elapsed"), Satir::Baslik);
        assert!(matches!(c.satir(b"100,10,5"), Satir::Ornek(_)));
    }

    #[test]
    fn ozet_dosyasi_ve_ikili_veri_ornek_vermez() {
        assert!(coz(OZET).0.is_empty());
        let mut c = Cozucu::default();
        assert_eq!(c.satir(&[0xff, 0, b',', 0xfe]), Satir::Atlandi);
        let genis = format!("fps,frametime,elapsed{}", ",x".repeat(100));
        assert_eq!(c.satir(genis.as_bytes()), Satir::Atlandi);
    }
}
