//! Pil izleme çekirdeği (GTK'sız): kapasite/durum/güç biçimleme,
//! kullanılabilirlik durum makinesi, demo üreticisi ve arka plan okuyucu.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::path::Path;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::Duration;

use kaynaklar::pil::{pilleri_oku, Birim, Kapasite, Pil, PilDurumu, PIL_KOKU};
use ortak::metin::{doldur, Dil, Metin};
use ortak::olcum::{Gpu, GpuEki};

use crate::bicim::{ondalik, watt};
use crate::konteyner::KullanilabilirlikDurumu;
use crate::veri::gpu_eklerini_esle;

const GORUNUR_ARALIK: Duration = Duration::from_secs(5);
const GIZLI_ARALIK: Duration = Duration::from_secs(60);
pub const EN_COK_PIL_GPU_PROGRAM: usize = 10;
const EN_COK_PIL_GPU: usize = 16;
const EN_COK_PIL_GPU_ISLEM: usize = 256;

/// Kapasiteyi birimine göre iki dilde biçimler (`µWh` -> `Wh`, `µAh` -> `mAh`).
pub fn kapasite_bicimle(deger: u64, birim: Birim, dil: Dil) -> String {
    match birim {
        Birim::MikroWattSaat => format!("{} Wh", ondalik(deger as f64 / 1_000_000.0, 1, dil)),
        Birim::MikroAmperSaat => {
            let mah = (deger as f64 / 1_000.0).round() as u64;
            format!("{mah} mAh")
        }
    }
}

/// Sağlık yüzdesini biçimler (yeni pilde 100'ü hafif aşabilir, 200'e kadar kırpılır).
pub fn saglik_yuzde_bicimle(yuzde: f32, dil: Dil) -> String {
    if !yuzde.is_finite() || yuzde < 0.0 {
        return "—".to_owned();
    }
    let v = yuzde.round().clamp(0.0, 200.0) as u32;
    match dil {
        Dil::Tr => format!("%{v}"),
        Dil::En => format!("{v}%"),
    }
}

pub fn pil_durumu_metni(durum: PilDurumu, m: &'static Metin) -> &'static str {
    match durum {
        PilDurumu::SarjOluyor => m.pil_durum_sarj_oluyor,
        PilDurumu::Bosaliyor => m.pil_durum_bosaliyor,
        PilDurumu::SarjOlmuyor => m.pil_durum_sarj_olmuyor,
        PilDurumu::Dolu => m.pil_durum_dolu,
        PilDurumu::Bilinmiyor => m.pil_durum_bilinmiyor,
    }
}

/// Gücü (W) ve duruma göre yönünü (şarj / tüketim) biçimler.
pub fn pil_guc_metni(guc_w: f32, durum: PilDurumu, dil: Dil, m: &'static Metin) -> String {
    let w = watt(guc_w, dil);
    match durum {
        PilDurumu::SarjOluyor => doldur(m.pil_guc_sarj, &[("guc", &w)]),
        PilDurumu::Bosaliyor => doldur(m.pil_guc_tuketim, &[("guc", &w)]),
        PilDurumu::SarjOlmuyor | PilDurumu::Dolu | PilDurumu::Bilinmiyor => w,
    }
}

/// Pildeyken harici ekran kartını kullanan programın toplulaştırılmış özeti.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GpuProgramOzeti {
    pub ad: String,
    pub vram_bayt: Option<u64>,
}

/// Pil boşalırken harici ekran kart(lar)ının durumu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PilHariciGpuDurumu {
    /// Pil boşalmıyor, harici kart yok ya da uyanık harici kartta çalışan program yok.
    Gizli,
    /// Pil boşalırken bütün harici kartlar uykuda; pil harcamıyor.
    Uykuda,
    /// Pil boşalırken harici kart(lar)ı kullanan programlar (VRAM büyükten küçüğe, en çok 10).
    Programlar(Vec<GpuProgramOzeti>),
}

/// Pil boşalırken harici ekran kart(lar)ının durumunu ve kullanan programları hesaplar.
///
/// Paylaşımlı (işlemci içi) kartlar sayılmaz; eski ajanda `ekler` boşsa kartlar harici
/// sayılır. Bütün harici kartlar uykudaysa olumlu `Uykuda` durumu döner.
pub fn pilden_harici_gpu_durumu(
    piller: &[Pil],
    gpular: &[Gpu],
    ekler: &[GpuEki],
    bilinmeyen_ad: &str,
) -> PilHariciGpuDurumu {
    if !piller.iter().any(|p| p.durum == PilDurumu::Bosaliyor) || gpular.is_empty() {
        return PilHariciGpuDurumu::Gizli;
    }

    let eslenmis = gpu_eklerini_esle(gpular, ekler);
    let harici: Vec<(&Gpu, &GpuEki)> = gpular
        .iter()
        .zip(&eslenmis)
        .take(EN_COK_PIL_GPU)
        .filter(|(_, ek)| !ek.paylasimli)
        .collect();

    if harici.is_empty() {
        return PilHariciGpuDurumu::Gizli;
    }

    if harici.iter().all(|(_, ek)| ek.uykuda) {
        return PilHariciGpuDurumu::Uykuda;
    }

    let mut toplam: HashMap<String, Option<u64>> = HashMap::new();
    for (gpu, ek) in harici {
        if ek.uykuda {
            continue;
        }
        for islem in gpu.islemler.iter().take(EN_COK_PIL_GPU_ISLEM) {
            let temiz = islem.ad.trim();
            let ad = if temiz.is_empty() {
                bilinmeyen_ad
            } else {
                temiz
            };
            match toplam.get_mut(ad) {
                Some(mevcut) => match (*mevcut, islem.vram) {
                    (Some(a), Some(b)) => *mevcut = Some(a.saturating_add(b)),
                    (None, Some(b)) => *mevcut = Some(b),
                    _ => {}
                },
                None => {
                    toplam.insert(ad.to_owned(), islem.vram);
                }
            }
        }
    }

    let mut sonuc: Vec<GpuProgramOzeti> = toplam
        .into_iter()
        .map(|(ad, vram_bayt)| GpuProgramOzeti { ad, vram_bayt })
        .collect();

    // VRAM'i bilinenler önce ve büyükten küçüğe; eşitse ada göre
    sonuc.sort_by(|a, b| match (a.vram_bayt, b.vram_bayt) {
        (Some(va), Some(vb)) => vb.cmp(&va).then_with(|| a.ad.cmp(&b.ad)),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => a.ad.cmp(&b.ad),
    });
    sonuc.truncate(EN_COK_PIL_GPU_PROGRAM);
    if sonuc.is_empty() {
        PilHariciGpuDurumu::Gizli
    } else {
        PilHariciGpuDurumu::Programlar(sonuc)
    }
}

/// `--demo` ve `--demo-sorun` için belirlenimli pil üreticisi (gerçek sysfs'e dokunmaz).
pub struct DemoPilUretici {
    adim: u64,
}

impl DemoPilUretici {
    pub fn yeni() -> Self {
        Self { adim: 0 }
    }

    pub fn uret(&mut self) -> Vec<Pil> {
        let t = self.adim as f64;
        self.adim = self.adim.wrapping_add(1);
        let guc = (12.6 + 1.8 * (t * 0.4).sin()) as f32;
        vec![Pil {
            ad: "BAT0".to_owned(),
            durum: PilDurumu::Bosaliyor,
            doluluk_yuzde: Some(78),
            kapasite: Some(Kapasite {
                birim: Birim::MikroWattSaat,
                simdi: Some(33_930_000),
                tam: Some(43_500_000),
                tasarim: Some(50_000_000),
            }),
            saglik_yuzde: Some(87.0),
            dongu: Some(214),
            guc_w: Some(guc),
        }]
    }
}

pub type PilKullanilabilirlik = KullanilabilirlikDurumu;

struct PaylasilanKontrol {
    gorunur: bool,
    kapat: bool,
    hemen_oku: bool,
}

pub struct PilKolu {
    kontrol: Arc<(Mutex<PaylasilanKontrol>, Condvar)>,
}

impl PilKolu {
    pub fn gorunurluk_ayarla(&self, gorunur: bool) {
        let mut d = self.kontrol.0.lock().unwrap_or_else(|e| e.into_inner());
        let degisti = d.gorunur != gorunur;
        d.gorunur = gorunur;
        if gorunur && degisti {
            d.hemen_oku = true;
            self.kontrol.1.notify_one();
        }
    }

    pub fn kapat(&self) {
        let mut d = self.kontrol.0.lock().unwrap_or_else(|e| e.into_inner());
        d.kapat = true;
        self.kontrol.1.notify_one();
    }
}

/// `/sys/class/power_supply` pil bilgisini arka planda (görünürken 5 sn, gizliyken 60 sn) okur.
pub fn arka_plan_baslat() -> Result<(PilKolu, Receiver<Vec<Pil>>), String> {
    let (tx, rx) = mpsc::sync_channel::<Vec<Pil>>(2);
    let kontrol = Arc::new((
        Mutex::new(PaylasilanKontrol {
            gorunur: false,
            kapat: false,
            hemen_oku: false,
        }),
        Condvar::new(),
    ));
    let k = kontrol.clone();

    thread::Builder::new()
        .name("pil-okuyucu".to_owned())
        .spawn(move || loop {
            let gorunur = {
                let mut d = k.0.lock().unwrap_or_else(|e| e.into_inner());
                if d.kapat {
                    return;
                }
                d.hemen_oku = false;
                d.gorunur
            };

            let piller = pilleri_oku(Path::new(PIL_KOKU));
            if matches!(tx.try_send(piller), Err(mpsc::TrySendError::Disconnected(_))) {
                return;
            }

            let bekle = if gorunur {
                GORUNUR_ARALIK
            } else {
                GIZLI_ARALIK
            };
            let d = k.0.lock().unwrap_or_else(|e| e.into_inner());
            let (son, _) = k
                .1
                .wait_timeout_while(d, bekle, |st| !st.kapat && !st.hemen_oku)
                .unwrap_or_else(|e| e.into_inner());
            if son.kapat {
                return;
            }
        })
        .map_err(|e| e.to_string())?;

    Ok((PilKolu { kontrol }, rx))
}

#[cfg(test)]
mod testler {
    use super::*;
    use ortak::metin::metin;

    #[test]
    fn kapasite_bicimi_iki_dilde_ve_iki_birimde() {
        assert_eq!(
            kapasite_bicimle(43_500_000, Birim::MikroWattSaat, Dil::Tr),
            "43,5 Wh"
        );
        assert_eq!(
            kapasite_bicimle(43_500_000, Birim::MikroWattSaat, Dil::En),
            "43.5 Wh"
        );
        assert_eq!(
            kapasite_bicimle(3_850_000, Birim::MikroAmperSaat, Dil::Tr),
            "3850 mAh"
        );
        assert_eq!(
            kapasite_bicimle(3_850_000, Birim::MikroAmperSaat, Dil::En),
            "3850 mAh"
        );
    }

    #[test]
    fn pil_durumu_ve_guc_yonu_iki_dilde() {
        let tr = metin(Dil::Tr);
        let en = metin(Dil::En);
        assert_eq!(pil_durumu_metni(PilDurumu::SarjOluyor, tr), "Şarj oluyor");
        assert_eq!(pil_durumu_metni(PilDurumu::Bosaliyor, tr), "Pilden çalışıyor");
        assert_eq!(
            pil_durumu_metni(PilDurumu::SarjOlmuyor, en),
            "Plugged in, not charging"
        );
        assert_eq!(
            pil_guc_metni(12.5, PilDurumu::Bosaliyor, Dil::Tr, tr),
            "12,5 W (tüketim)"
        );
        assert_eq!(
            pil_guc_metni(30.0, PilDurumu::SarjOluyor, Dil::En, en),
            "30.0 W (charging)"
        );
        assert_eq!(saglik_yuzde_bicimle(87.0, Dil::Tr), "%87");
        assert_eq!(saglik_yuzde_bicimle(102.0, Dil::En), "102%");
    }

    #[test]
    fn demo_pil_beklenen_degerleri_uretir() {
        let mut u = DemoPilUretici::yeni();
        let p = u.uret();
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].doluluk_yuzde, Some(78));
        assert_eq!(p[0].saglik_yuzde, Some(87.0));
        assert_eq!(p[0].dongu, Some(214));
    }

    fn ornek_pil(durum: PilDurumu) -> Pil {
        Pil {
            ad: "BAT0".to_owned(),
            durum,
            doluluk_yuzde: Some(60),
            kapasite: None,
            saglik_yuzde: None,
            dongu: None,
            guc_w: None,
        }
    }

    fn ornek_gpu(islemler: Vec<(&str, Option<u64>)>) -> Gpu {
        use ortak::olcum::GpuIslem;
        Gpu {
            ad: "NVIDIA Test".to_owned(),
            mimari: None,
            surucu: None,
            kullanim_yuzde: None,
            bellek_denetleyici_yuzde: None,
            kodlayici_yuzde: None,
            cozucu_yuzde: None,
            vram_kullanilan: None,
            vram_toplam: None,
            sicaklik_c: None,
            yavaslama_sicakligi_c: None,
            guc_w: None,
            guc_siniri_w: None,
            fan_yuzde: None,
            cekirdek_mhz: None,
            cekirdek_en_cok_mhz: None,
            bellek_mhz: None,
            bellek_en_cok_mhz: None,
            performans_durumu: None,
            pcie_nesil: None,
            pcie_hat: None,
            pcie_gonderim_bayt_sn: None,
            pcie_alim_bayt_sn: None,
            kisitlama_nedenleri: Vec::new(),
            islemler: islemler
                .into_iter()
                .enumerate()
                .map(|(i, (ad, vram))| GpuIslem {
                    pid: 100 + i as u32,
                    ad: ad.to_owned(),
                    vram,
                })
                .collect(),
        }
    }

    #[test]
    fn pilden_gpu_programlari_toplanir_siralanir_ve_onla_sinirlanir() {
        let piller = vec![ornek_pil(PilDurumu::Bosaliyor)];
        let gpular = vec![
            ornek_gpu(vec![
                ("firefox", Some(300)),
                ("blender", Some(1500)),
                ("firefox", Some(200)),
                ("xorg", None),
                ("gnome-shell", Some(400)),
                ("app-a", None),
                ("p1", Some(10)),
                ("p2", Some(20)),
                ("p3", Some(30)),
                ("p4", Some(40)),
                ("p5", Some(50)),
                ("p6", Some(60)),
                ("p7", Some(70)),
                ("p8", Some(80)),
            ]),
            ornek_gpu(vec![("firefox", Some(100)), ("xorg", Some(90))]),
        ];

        let PilHariciGpuDurumu::Programlar(liste) =
            pilden_harici_gpu_durumu(&piller, &gpular, &[], "Bilinmeyen")
        else {
            panic!("Programlar bekleniyordu");
        };
        assert_eq!(liste.len(), EN_COK_PIL_GPU_PROGRAM);
        assert_eq!(
            liste[0],
            GpuProgramOzeti {
                ad: "blender".to_owned(),
                vram_bayt: Some(1500),
            }
        );
        // firefox: 300 + 200 + 100 = 600
        assert_eq!(
            liste[1],
            GpuProgramOzeti {
                ad: "firefox".to_owned(),
                vram_bayt: Some(600),
            }
        );
        assert_eq!(
            liste[2],
            GpuProgramOzeti {
                ad: "gnome-shell".to_owned(),
                vram_bayt: Some(400),
            }
        );
        // xorg: None + Some(90) -> Some(90)
        assert_eq!(
            liste[3],
            GpuProgramOzeti {
                ad: "xorg".to_owned(),
                vram_bayt: Some(90),
            }
        );
        // None değerli app-a son sırada (ilk 10 dışında kaldı)
        assert!(!liste.iter().any(|x| x.ad == "app-a"));

        // None olanların Some'dan sonra geldiğini ve ada göre sıralandığını doğrula
        let PilHariciGpuDurumu::Programlar(kucuk) = pilden_harici_gpu_durumu(
            &piller,
            &[ornek_gpu(vec![
                ("z-yok", None),
                ("a-yok", None),
                ("b-var", Some(50)),
                ("  ", None),
            ])],
            &[],
            "Bilinmeyen",
        ) else {
            panic!("Programlar bekleniyordu");
        };
        assert_eq!(
            kucuk,
            vec![
                GpuProgramOzeti {
                    ad: "b-var".to_owned(),
                    vram_bayt: Some(50),
                },
                GpuProgramOzeti {
                    ad: "Bilinmeyen".to_owned(),
                    vram_bayt: None,
                },
                GpuProgramOzeti {
                    ad: "a-yok".to_owned(),
                    vram_bayt: None,
                },
                GpuProgramOzeti {
                    ad: "z-yok".to_owned(),
                    vram_bayt: None,
                },
            ]
        );
    }

    #[test]
    fn pilden_harici_gpu_paylasimli_sayilmaz_uykuda_olumlu_doner() {
        use ortak::olcum::GpuSatici;

        let dolu_gpu = vec![ornek_gpu(vec![("blender", Some(1024))])];
        let bosaliyor = vec![ornek_pil(PilDurumu::Bosaliyor)];

        // Yalnız Bosaliyor durumunda görünür
        assert!(matches!(
            pilden_harici_gpu_durumu(&bosaliyor, &dolu_gpu, &[], "?"),
            PilHariciGpuDurumu::Programlar(ref v) if v.len() == 1
        ));

        // Şarjda, dolu, şarj olmuyor, bilinmiyor -> gizli
        for durum in [
            PilDurumu::SarjOluyor,
            PilDurumu::Dolu,
            PilDurumu::SarjOlmuyor,
            PilDurumu::Bilinmiyor,
        ] {
            assert_eq!(
                pilden_harici_gpu_durumu(&[ornek_pil(durum)], &dolu_gpu, &[], "?"),
                PilHariciGpuDurumu::Gizli,
                "durum={durum:?}"
            );
        }

        // Pil yok / GPU yok / aktif harici kartta işlem yok -> gizli
        assert_eq!(
            pilden_harici_gpu_durumu(&[], &dolu_gpu, &[], "?"),
            PilHariciGpuDurumu::Gizli
        );
        assert_eq!(
            pilden_harici_gpu_durumu(&bosaliyor, &[], &[], "?"),
            PilHariciGpuDurumu::Gizli
        );
        assert_eq!(
            pilden_harici_gpu_durumu(&bosaliyor, &[ornek_gpu(vec![])], &[], "?"),
            PilHariciGpuDurumu::Gizli
        );

        // Yalnız paylaşımlı kart (Intel / AMD APU) -> sayılmaz, gizli.
        let paylasimli_ek = vec![GpuEki {
            satici: GpuSatici::Intel,
            paylasimli: true,
            ..Default::default()
        }];
        assert_eq!(
            pilden_harici_gpu_durumu(&bosaliyor, &dolu_gpu, &paylasimli_ek, "?"),
            PilHariciGpuDurumu::Gizli
        );

        // Harici kart uykuda + paylaşımlı kart aktif -> harici uykuda, olumlu durum.
        let gpular = vec![ornek_gpu(vec![]), ornek_gpu(vec![("firefox", None)])];
        let ekler = vec![
            GpuEki {
                satici: GpuSatici::Amd,
                paylasimli: false,
                uykuda: true,
                ..Default::default()
            },
            GpuEki {
                satici: GpuSatici::Amd,
                paylasimli: true,
                uykuda: false,
                ..Default::default()
            },
        ];
        assert_eq!(
            pilden_harici_gpu_durumu(&bosaliyor, &gpular, &ekler, "?"),
            PilHariciGpuDurumu::Uykuda
        );
    }
}
