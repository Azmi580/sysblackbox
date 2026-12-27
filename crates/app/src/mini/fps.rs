//! Mini pencere için arka planda çalışan hafif FPS okuyucu.
//!
//! Kayıt klasörünü oluşturmaz ve eski/bitmiş büyük MangoHud CSV dosyalarını
//! açmaz; yalnızca taze yazılmakta olan bir kayıt varken son 1 saniyelik
//! örnek penceresinden ortalama FPS hesaplar.

use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TrySendError};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, SystemTime};

use oyun::bicim::Ornek;
use oyun::istatistik::{yontem, Yontem};
use oyun::izleyici::{oyun_adi, Durum, Izleyici, Sinir};

use crate::oyun_durum::oyun_kayit_klasoru;
use crate::veri::DemoKipi;

/// Mini göstergedeki kayar ortalama FPS penceresi (1 saniye).
pub const FPS_PENCERE_NS: u64 = 1_000_000_000;
const EN_COK_ORNEK: usize = 4_096;
const UYKU_DILIMI_MS: u64 = 100;

fn ozet_dosyasi_var_mi(kayit: &Path) -> bool {
    let Some(govde) = kayit.file_stem() else {
        return false;
    };
    let mut ad = govde.to_owned();
    ad.push("_summary.csv");
    fs::symlink_metadata(kayit.with_file_name(ad))
        .is_ok_and(|m| !m.file_type().is_symlink() && m.is_file())
}

/// Klasörde şu an taze olarak yazılmakta olan (bitmemiş) bir MangoHud kaydı var mı?
///
/// Klasörü oluşturmaz; sembolik bağları ve `_summary.csv` eşliği bulunan bitmiş
/// kayıtları atlar.
pub fn taze_kayit_var_mi(klasor: &Path, durgun: Duration, simdi: SystemTime) -> bool {
    let Ok(meta) = fs::symlink_metadata(klasor) else {
        return false;
    };
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return false;
    }
    let Ok(girdiler) = fs::read_dir(klasor) else {
        return false;
    };

    for girdi in girdiler.flatten() {
        let yol = girdi.path();
        if oyun_adi(&yol).is_none() {
            continue;
        }
        // `DirEntry::metadata` sembolik bağı izlemez.
        let Ok(bilgi) = girdi.metadata() else {
            continue;
        };
        if bilgi.file_type().is_symlink() || !bilgi.is_file() {
            continue;
        }
        let Ok(yazilma) = bilgi.modified() else {
            continue;
        };
        let fark = simdi.duration_since(yazilma).or_else(|e| {
            let ileri = e.duration();
            if ileri <= durgun {
                Ok(ileri)
            } else {
                Err(e)
            }
        });
        if !fark.is_ok_and(|f| f <= durgun) {
            continue;
        }
        if ozet_dosyasi_var_mi(&yol) {
            continue;
        }
        return true;
    }

    false
}

/// Tamponda yalnızca son `pencere_ns` aralığındaki ve üst sınır içindeki örnekleri tutar.
pub fn son_saniye_kirp(tampon: &mut VecDeque<Ornek>, pencere_ns: u64) {
    let Some(son_ns) = tampon.back().map(|o| o.gecen_ns) else {
        return;
    };
    while let Some(ilk) = tampon.front() {
        if son_ns.saturating_sub(ilk.gecen_ns) > pencere_ns {
            tampon.pop_front();
        } else {
            break;
        }
    }
    while tampon.len() > EN_COK_ORNEK {
        tampon.pop_front();
    }
}

/// Verilen örneklerden sıralama yapmadan O(n) ortalama FPS hesaplar.
///
/// Formül `oyun::istatistik::istatistik(ornekler).ort_fps` ile birebir özdeştir.
pub fn fps_hesapla(ornekler: &[Ornek]) -> Option<f64> {
    if ornekler.is_empty() {
        return None;
    }
    match yontem(ornekler) {
        Yontem::HerKare => {
            let mut n = 0usize;
            let mut toplam_ms = 0.0_f64;
            for o in ornekler {
                if o.kare_ms.is_finite() && o.kare_ms > 0.0 {
                    toplam_ms += o.kare_ms;
                    n += 1;
                }
            }
            if n == 0 || !toplam_ms.is_finite() || toplam_ms <= 0.0 {
                return None;
            }
            Some(1000.0 * n as f64 / toplam_ms)
        }
        Yontem::Ornekleme => {
            let mut n = 0usize;
            let mut agirlik_toplami = 0.0_f64;
            for o in ornekler {
                if o.kare_ms.is_finite() && o.kare_ms > 0.0 {
                    agirlik_toplami += 1.0 / o.kare_ms;
                    n += 1;
                }
            }
            if n == 0 || !agirlik_toplami.is_finite() || agirlik_toplami <= 0.0 {
                return None;
            }
            Some(1000.0 * agirlik_toplami / n as f64)
        }
    }
}

/// Tembel `Izleyici` yöneten test edilebilir FPS takipçisi.
pub(crate) struct FpsTakipci {
    klasor: PathBuf,
    sinir: Sinir,
    izleyici: Option<Izleyici>,
    tampon: VecDeque<Ornek>,
}

impl FpsTakipci {
    pub(crate) fn yeni(klasor: PathBuf, sinir: Sinir) -> Self {
        Self {
            klasor,
            sinir,
            izleyici: None,
            tampon: VecDeque::new(),
        }
    }

    fn sifirla(&mut self) {
        self.izleyici = None;
        self.tampon.clear();
    }

    pub(crate) fn yokla(&mut self, durdur: &AtomicBool) -> Option<u32> {
        self.yokla_an(SystemTime::now(), durdur)
    }

    pub(crate) fn yokla_an(&mut self, simdi: SystemTime, durdur: &AtomicBool) -> Option<u32> {
        if !taze_kayit_var_mi(&self.klasor, self.sinir.durgun, simdi) {
            self.sifirla();
            return None;
        }

        let izleyici = self
            .izleyici
            .get_or_insert_with(|| Izleyici::yeni(&self.klasor, self.sinir.clone()));

        let (son_durum, sinir_asildi) = loop {
            if durdur.load(Ordering::Relaxed) {
                return None;
            }
            let Ok(yoklama) = izleyici.yokla() else {
                self.sifirla();
                return None;
            };
            if yoklama.yeni_kayit {
                self.tampon.clear();
            }
            if yoklama.sinir_asildi {
                self.tampon.clear();
            } else {
                self.tampon.extend(yoklama.ornekler);
                son_saniye_kirp(&mut self.tampon, FPS_PENCERE_NS);
            }
            if !yoklama.devami_var {
                break (yoklama.durum, yoklama.sinir_asildi);
            }
        };

        if son_durum == Durum::Yaziliyor && !sinir_asildi {
            let dilim = self.tampon.make_contiguous();
            fps_hesapla(dilim)
                .filter(|f| f.is_finite() && *f >= 0.0)
                .map(|f| f.round().clamp(0.0, u32::MAX as f64) as u32)
        } else if sinir_asildi {
            self.tampon.clear();
            None
        } else {
            self.sifirla();
            None
        }
    }

    #[cfg(test)]
    fn izleyici_acik_mi(&self) -> bool {
        self.izleyici.is_some()
    }
}

fn demo_fps_uret(adim: u64, sorun: bool) -> u32 {
    let faz = adim as f64 * 0.45;
    let dalga = faz.sin();
    let fps = if sorun {
        87.0 + 9.0 * dalga
    } else {
        125.0 + 7.0 * dalga
    };
    fps.round().clamp(0.0, u32::MAX as f64) as u32
}

fn kesilebilir_uyu(sure: Duration, durdur: &AtomicBool) {
    let mut kalan = sure;
    let dilim = Duration::from_millis(UYKU_DILIMI_MS);
    while !kalan.is_zero() && !durdur.load(Ordering::Relaxed) {
        let bekle = kalan.min(dilim);
        thread::sleep(bekle);
        kalan = kalan.saturating_sub(bekle);
    }
}

/// Arka plan FPS okuyucu iş parçacığını başlatır; yalnızca değer değiştiğinde gönderir.
pub fn baslat(demo: DemoKipi, yenileme_ms: u64, durdur: Arc<AtomicBool>) -> Receiver<Option<u32>> {
    let (gonder, al) = mpsc::sync_channel::<Option<u32>>(4);
    let aralik = Duration::from_millis(yenileme_ms.max(500));

    let _ = thread::Builder::new()
        .name("mini-fps".to_owned())
        .spawn(move || {
            let mut son_gonderilen: Option<u32> = None;

            if demo.etkin() {
                let sorun = matches!(demo, DemoKipi::Sorun);
                let mut adim = 0_u64;
                while !durdur.load(Ordering::Relaxed) {
                    let yeni = Some(demo_fps_uret(adim, sorun));
                    adim = adim.wrapping_add(1);
                    if yeni != son_gonderilen {
                        match gonder.try_send(yeni) {
                            Ok(()) => son_gonderilen = yeni,
                            Err(TrySendError::Full(_)) => {}
                            Err(TrySendError::Disconnected(_)) => break,
                        }
                    }
                    kesilebilir_uyu(aralik, &durdur);
                }
                return;
            }

            let Some(klasor) = oyun_kayit_klasoru() else {
                return;
            };
            let mut takipci = FpsTakipci::yeni(klasor, Sinir::default());

            while !durdur.load(Ordering::Relaxed) {
                let yeni = takipci.yokla(&durdur);
                if yeni != son_gonderilen {
                    match gonder.try_send(yeni) {
                        Ok(()) => son_gonderilen = yeni,
                        Err(TrySendError::Full(_)) => {}
                        Err(TrySendError::Disconnected(_)) => break,
                    }
                }
                kesilebilir_uyu(aralik, &durdur);
            }
        });

    al
}

#[cfg(test)]
mod testler {
    use super::*;
    use oyun::istatistik::istatistik;
    use std::fs::File;
    use std::sync::atomic::AtomicU64;

    static TEST_SAYAC: AtomicU64 = AtomicU64::new(0);

    const KAYIT_ADI: &str = "oyun_2026-01-02_10-00-00.csv";
    const OZET_ADI: &str = "oyun_2026-01-02_10-00-00_summary.csv";

    fn gecici_klasor() -> PathBuf {
        let sira = TEST_SAYAC.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!("sbb-mini-fps-{}-{sira}", std::process::id()))
    }

    fn zaman_ver(yol: &Path, zaman: SystemTime) {
        File::options()
            .write(true)
            .open(yol)
            .unwrap()
            .set_modified(zaman)
            .unwrap();
    }

    fn ornek_csv(kare_msler: &[f64]) -> String {
        let mut s = String::from(
            "os,cpu,gpu,ram,kernel,driver,cpuscheduler\n\
             Linux,CPU,GPU,16GB,6.8,550,none\n\
             fps,frametime,cpu_load,gpu_load,cpu_temp,gpu_temp,gpu_core_clock,gpu_mem_clock,gpu_vram_used,gpu_power,ram_used,elapsed\n",
        );
        let mut gecen_ns = 0_u64;
        for &ms in kare_msler {
            gecen_ns += (ms * 1e6) as u64;
            let fps = 1000.0 / ms;
            s.push_str(&format!(
                "{fps:.2},{ms:.2},20,50,60,65,2000,7000,4.0,100,8.0,{gecen_ns}\n"
            ));
        }
        s
    }

    #[test]
    fn taze_kayit_filtreleme_ve_guvenlik() {
        let klasor = gecici_klasor();
        let disari = gecici_klasor();
        let _ = fs::remove_dir_all(&klasor);
        let _ = fs::remove_dir_all(&disari);

        let simdi = SystemTime::now();
        let durgun = Duration::from_secs(5);

        // Klasör yoksa false döner ve klasörü oluşturmaz.
        assert!(!taze_kayit_var_mi(&klasor, durgun, simdi));
        assert!(!klasor.exists());

        fs::create_dir_all(&klasor).unwrap();
        fs::create_dir_all(&disari).unwrap();

        // Sembolik bağ atlanır.
        let dis_dosya = disari.join(KAYIT_ADI);
        fs::write(&dis_dosya, ornek_csv(&[10.0])).unwrap();
        zaman_ver(&dis_dosya, simdi);
        let bag = klasor.join(KAYIT_ADI);
        std::os::unix::fs::symlink(&dis_dosya, &bag).unwrap();
        assert!(!taze_kayit_var_mi(&klasor, durgun, simdi));
        fs::remove_file(&bag).unwrap();

        // Eski kayıt atlanır.
        let kayit_yolu = klasor.join(KAYIT_ADI);
        fs::write(&kayit_yolu, ornek_csv(&[10.0])).unwrap();
        zaman_ver(&kayit_yolu, simdi - Duration::from_secs(30));
        assert!(!taze_kayit_var_mi(&klasor, durgun, simdi));

        // Taze kayıt yakalanır.
        zaman_ver(&kayit_yolu, simdi - Duration::from_secs(1));
        assert!(taze_kayit_var_mi(&klasor, durgun, simdi));

        // Yanına _summary.csv yazılınca bitmiş sayılır ve atlanır.
        let ozet_yolu = klasor.join(OZET_ADI);
        fs::write(&ozet_yolu, "ozet\n").unwrap();
        assert!(!taze_kayit_var_mi(&klasor, durgun, simdi));

        let _ = fs::remove_dir_all(&klasor);
        let _ = fs::remove_dir_all(&disari);
    }

    #[test]
    fn fps_hesapla_istatistik_ort_fps_ile_eslesir() {
        assert_eq!(fps_hesapla(&[]), None);

        // HerKare yöntemi: ardışık aralıklar kare süresiyle uyumlu.
        let mut gecen = 0_u64;
        let her_kare: Vec<Ornek> = [8.0, 10.0, 12.5, 16.0, 10.0, 8.0, 10.0, 20.0]
            .into_iter()
            .map(|kare_ms| {
                gecen += (kare_ms * 1e6) as u64;
                Ornek { gecen_ns: gecen, kare_ms }
            })
            .collect();
        let beklenen_hk = istatistik(&her_kare).unwrap();
        assert_eq!(beklenen_hk.yontem, Yontem::HerKare);
        let sonuc_hk = fps_hesapla(&her_kare).unwrap();
        assert!((sonuc_hk - beklenen_hk.ort_fps).abs() < 1e-9);

        // Ornekleme yöntemi: 100 ms aralıklarla örneklenmiş kareler.
        let ornekleme: Vec<Ornek> = [5.0, 20.0, 10.0, 25.0, 5.0, 12.5]
            .into_iter()
            .enumerate()
            .map(|(i, kare_ms)| Ornek {
                gecen_ns: (i as u64 + 1) * 100_000_000,
                kare_ms,
            })
            .collect();
        let beklenen_or = istatistik(&ornekleme).unwrap();
        assert_eq!(beklenen_or.yontem, Yontem::Ornekleme);
        let sonuc_or = fps_hesapla(&ornekleme).unwrap();
        assert!((sonuc_or - beklenen_or.ort_fps).abs() < 1e-9);
    }

    #[test]
    fn son_saniye_kirp_yalniz_son_pencereyi_tutar() {
        let mut tampon = VecDeque::new();
        for sn_onda in 0..25_u64 {
            tampon.push_back(Ornek {
                gecen_ns: sn_onda * 100_000_000,
                kare_ms: 10.0,
            });
        }
        son_saniye_kirp(&mut tampon, FPS_PENCERE_NS);
        // Son değer 2.4 s -> [1.4 s, 2.4 s] yani 11 örnek kalır.
        assert_eq!(tampon.len(), 11);
        assert_eq!(tampon.front().unwrap().gecen_ns, 1_400_000_000);
        assert_eq!(tampon.back().unwrap().gecen_ns, 2_400_000_000);
    }

    #[test]
    fn takipci_eski_dosyayi_acmaz_taze_kayitta_fps_verir_bitince_sifirlar() {
        let klasor = gecici_klasor();
        let _ = fs::remove_dir_all(&klasor);
        fs::create_dir_all(&klasor).unwrap();

        let durdur = AtomicBool::new(false);
        let sinir = Sinir::default();
        let mut takipci = FpsTakipci::yeni(klasor.clone(), sinir);
        let simdi = SystemTime::now();

        // Eski büyük dosya varken Izleyici hiç açılmadan None döner.
        let yol = klasor.join(KAYIT_ADI);
        fs::write(&yol, ornek_csv(&[10.0; 500])).unwrap();
        zaman_ver(&yol, simdi - Duration::from_secs(60));
        assert_eq!(takipci.yokla_an(simdi, &durdur), None);
        assert!(!takipci.izleyici_acik_mi());

        // Taze dosya yazılınca Some(100) döner.
        fs::write(&yol, ornek_csv(&[10.0; 20])).unwrap();
        zaman_ver(&yol, SystemTime::now());
        assert_eq!(takipci.yokla(&durdur), Some(100));
        assert!(takipci.izleyici_acik_mi());

        // Durgun olunca sıfırlanır ve None döner.
        zaman_ver(&yol, SystemTime::now() - Duration::from_secs(30));
        assert_eq!(takipci.yokla(&durdur), None);
        assert!(!takipci.izleyici_acik_mi());

        // Taze dosya ama _summary.csv varsa Bitti sayılır ve None döner.
        zaman_ver(&yol, SystemTime::now());
        fs::write(klasor.join(OZET_ADI), "ozet\n").unwrap();
        assert_eq!(takipci.yokla(&durdur), None);
        assert!(!takipci.izleyici_acik_mi());

        let _ = fs::remove_dir_all(&klasor);
    }

    #[test]
    fn takipci_sinir_asilinca_bayat_fps_vermez() {
        let klasor = gecici_klasor();
        let _ = fs::remove_dir_all(&klasor);
        fs::create_dir_all(&klasor).unwrap();

        let durdur = AtomicBool::new(false);
        let sinir = Sinir {
            en_cok_ornek: 5,
            ..Sinir::default()
        };
        let mut takipci = FpsTakipci::yeni(klasor.clone(), sinir);
        let yol = klasor.join(KAYIT_ADI);

        // İlk okumada 4 örnek sınır altında: FPS döner.
        fs::write(&yol, ornek_csv(&[10.0; 4])).unwrap();
        zaman_ver(&yol, SystemTime::now());
        assert_eq!(takipci.yokla(&durdur), Some(100));

        // Dosya büyüyüp örnek sınırını aşınca bayat FPS dönmez, None döner.
        fs::write(&yol, ornek_csv(&[10.0; 20])).unwrap();
        zaman_ver(&yol, SystemTime::now());
        assert_eq!(takipci.yokla(&durdur), None);
        // Sonraki yoklamada da None kalır.
        assert_eq!(takipci.yokla(&durdur), None);

        let _ = fs::remove_dir_all(&klasor);
    }
}
