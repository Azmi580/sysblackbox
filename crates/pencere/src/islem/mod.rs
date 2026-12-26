//! Pencere tarafı işlem tarayıcı iş parçacığı, bekleme gecikmesi ölçümü,
//! demo üreteci ve güvenli sonlandırma.
//!
//! `/proc` tarama ve `.desktop` uygulama eşleme çekirdeği `ortak::islem` içindedir.

pub mod sonlandir;

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::Read;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TrySendError};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

pub use ortak::islem::IslemBilgisi;
use ortak::islem::proc::ProcTarayici;
use ortak::islem::uygulama::UygulamaDizini;
use ortak::metin::{metin, Dil};

use crate::islem::sonlandir::kendi_uid;

const EN_COK_SCHEDSTAT_BAYT: u64 = 512;

/// `ortak::islem::IslemBilgisi` üzerine pencereye özel bekleme gecikmesi eklenmiş kayıt.
#[derive(Debug, Clone)]
pub struct PencereIslem {
    pub bilgi: IslemBilgisi,
    /// İki tarama arasında `/proc/PID/schedstat` 2. alanından türetilen bekleme (ms/sn).
    /// İlk örnekte, PID yeniden kullanımında, sayaç geri gidişinde veya okunamama durumunda `None`.
    pub bekleme_ms_sn: Option<f64>,
}

/// `/proc/PID/schedstat` içeriğinden 2. alanı (sıra bekleme süresi, ns) ayrıştırır.
pub fn schedstat_bekleme_ns_ayristir(metin: &str) -> Option<u64> {
    metin.split_whitespace().nth(1)?.parse::<u64>().ok()
}

/// İki okuma arasındaki bekleme nanosaniyesi farkından `ms/sn` hızını hesaplar.
///
/// Sayaç geri giderse veya geçen süre sıfırsa `None` döner.
pub fn bekleme_ms_sn_hesapla(onceki_ns: u64, yeni_ns: u64, gecen_ns: u128) -> Option<f64> {
    if gecen_ns == 0 || yeni_ns < onceki_ns {
        return None;
    }
    let fark_ns = (yeni_ns - onceki_ns) as f64;
    let deger = (fark_ns * 1000.0) / (gecen_ns as f64);
    (deger.is_finite() && deger >= 0.0).then_some(deger)
}

/// Her `(pid, baslangic_zamani)` için son `schedstat` örneğini ve monotonik okuma anını tutar.
#[derive(Default)]
pub struct BeklemeTakipcisi {
    oncekiler: HashMap<(u32, u64), (u64, Instant)>,
}

impl BeklemeTakipcisi {
    pub fn yeni() -> Self {
        Self::default()
    }

    pub fn temizle(&mut self) {
        self.oncekiler.clear();
    }

    /// Tek bir süreç için yeni `schedstat` değerini işler.
    pub fn olc(
        &mut self,
        pid: u32,
        baslangic_zamani: u64,
        yeni_ns: Option<u64>,
        an: Instant,
    ) -> Option<f64> {
        let anahtar = (pid, baslangic_zamani);
        let Some(ns) = yeni_ns else {
            self.oncekiler.remove(&anahtar);
            return None;
        };

        let sonuc = match self.oncekiler.get(&anahtar).copied() {
            Some((onceki_ns, onceki_an)) => {
                let gecen_ns = an.saturating_duration_since(onceki_an).as_nanos();
                bekleme_ms_sn_hesapla(onceki_ns, ns, gecen_ns)
            }
            None => None,
        };
        self.oncekiler.insert(anahtar, (ns, an));
        sonuc
    }

    /// Artık mevcut olmayan süreçlerin kayıtlarını temizler.
    pub fn canlilari_tut(&mut self, canlilar: &HashSet<(u32, u64)>) {
        self.oncekiler.retain(|k, _| canlilar.contains(k));
    }
}

fn schedstat_oku(pid: u32) -> (Option<u64>, Instant) {
    let yol = format!("/proc/{pid}/schedstat");
    let dosya = match File::open(&yol) {
        Ok(d) => d,
        Err(_) => return (None, Instant::now()),
    };
    let mut icerik = String::new();
    let okundu = dosya
        .take(EN_COK_SCHEDSTAT_BAYT)
        .read_to_string(&mut icerik)
        .is_ok();
    let an = Instant::now();
    if !okundu {
        return (None, an);
    }
    (schedstat_bekleme_ns_ayristir(&icerik), an)
}

/// Arka plan işlem tarayıcısını başlatır.
///
/// Yalnız `etkin` bayrağı `true` iken (~2 saniyede bir) `/proc` taraması yapar;
/// başka sayfaya geçildiğinde durur, `durdur` `true` olunca iş parçacığı biter.
pub fn baslat(
    demo: bool,
    dil: Dil,
    etkin: Arc<AtomicBool>,
    durdur: Arc<AtomicBool>,
) -> Receiver<Vec<PencereIslem>> {
    let (tx, rx) = mpsc::sync_channel::<Vec<PencereIslem>>(2);

    let _ = thread::Builder::new()
        .name("islem-tarayici".to_owned())
        .spawn(move || {
            if demo {
                demo_dongusu(tx, dil, etkin, durdur);
            } else {
                gercek_dongu(tx, dil, etkin, durdur);
            }
        });

    rx
}

fn kesilebilir_bekle(sure: Duration, etkin: &AtomicBool, durdur: &AtomicBool) {
    let adim = Duration::from_millis(100);
    let mut kalan = sure;
    while !kalan.is_zero() && !durdur.load(Ordering::Relaxed) && etkin.load(Ordering::Relaxed) {
        let bekle = kalan.min(adim);
        thread::sleep(bekle);
        kalan = kalan.saturating_sub(bekle);
    }
}

fn gercek_dongu(
    tx: mpsc::SyncSender<Vec<PencereIslem>>,
    dil: Dil,
    etkin: Arc<AtomicBool>,
    durdur: Arc<AtomicBool>,
) {
    let uygulamalar = UygulamaDizini::tara_varsayilan(dil);
    let mut tarayici = ProcTarayici::yeni();
    let mut bekleme = BeklemeTakipcisi::yeni();
    let mut once_etkin = false;

    while !durdur.load(Ordering::Relaxed) {
        if !etkin.load(Ordering::Relaxed) {
            if once_etkin {
                // Tarama durup yeniden başlayınca bayat fark üretilmesin.
                bekleme.temizle();
                tarayici = ProcTarayici::yeni();
                once_etkin = false;
            }
            thread::sleep(Duration::from_millis(120));
            continue;
        }
        once_etkin = true;

        let ham_liste = tarayici.tara(&uygulamalar);
        let mut canlilar = HashSet::with_capacity(ham_liste.len());
        let mut sonuc = Vec::with_capacity(ham_liste.len());

        for bilgi in ham_liste {
            let anahtar = (bilgi.pid, bilgi.baslangic_zamani);
            canlilar.insert(anahtar);
            let (ns, an) = schedstat_oku(bilgi.pid);
            let bekleme_ms_sn = bekleme.olc(bilgi.pid, bilgi.baslangic_zamani, ns, an);
            sonuc.push(PencereIslem {
                bilgi,
                bekleme_ms_sn,
            });
        }
        bekleme.canlilari_tut(&canlilar);

        match tx.try_send(sonuc) {
            Ok(()) | Err(TrySendError::Full(_)) => {}
            Err(TrySendError::Disconnected(_)) => return,
        }

        kesilebilir_bekle(Duration::from_secs(2), &etkin, &durdur);
    }
}

fn demo_dongusu(
    tx: mpsc::SyncSender<Vec<PencereIslem>>,
    dil: Dil,
    etkin: Arc<AtomicBool>,
    durdur: Arc<AtomicBool>,
) {
    let mut adim = 0_u64;
    let uid = kendi_uid();

    while !durdur.load(Ordering::Relaxed) {
        if !etkin.load(Ordering::Relaxed) {
            thread::sleep(Duration::from_millis(120));
            continue;
        }

        let liste = demo_islemler(adim, uid, dil);
        match tx.try_send(liste) {
            Ok(()) | Err(TrySendError::Full(_)) => {}
            Err(TrySendError::Disconnected(_)) => return,
        }
        adim = adim.wrapping_add(1);
        kesilebilir_bekle(Duration::from_secs(2), &etkin, &durdur);
    }
}

fn demo_islemler(adim: u64, uid: u32, dil: Dil) -> Vec<PencereIslem> {
    let m = metin(dil);
    let t = adim as f32 * 0.5;
    let mib = 1024_u64 * 1024;
    let dalga = |faz: f32, taban: f32, genlik: f32| -> f32 {
        (taban + ((t + faz).sin() * 0.5 + 0.5) * genlik).clamp(0.0, 100.0)
    };

    vec![
        PencereIslem {
            bilgi: IslemBilgisi {
                pid: 4821,
                baslangic_zamani: 12_400,
                uid,
                kullanici: m.islem_demo_kullanici.to_owned(),
                comm: "firefox".to_owned(),
                ad: "Firefox".to_owned(),
                simge: Some("firefox".to_owned()),
                uygulama_mi: true,
                cpu_yuzde: dalga(0.0, 4.2, 8.5),
                ram_bayt: 1_420 * mib,
                disk_okuma_bayt_sn: Some(240_000),
                disk_yazma_bayt_sn: Some(65_000),
            },
            bekleme_ms_sn: Some(dalga(0.3, 1.8, 4.6) as f64),
        },
        PencereIslem {
            bilgi: IslemBilgisi {
                pid: 6104,
                baslangic_zamani: 19_850,
                uid,
                kullanici: m.islem_demo_kullanici.to_owned(),
                comm: "nautilus".to_owned(),
                ad: m.islem_demo_dosyalar.to_owned(),
                simge: Some("org.gnome.Nautilus".to_owned()),
                uygulama_mi: true,
                cpu_yuzde: dalga(1.2, 0.4, 1.8),
                ram_bayt: 185 * mib,
                disk_okuma_bayt_sn: Some(1_250_000),
                disk_yazma_bayt_sn: Some(18_000),
            },
            bekleme_ms_sn: Some(dalga(1.1, 0.3, 1.1) as f64),
        },
        PencereIslem {
            bilgi: IslemBilgisi {
                pid: 9312,
                baslangic_zamani: 41_200,
                uid,
                kullanici: m.islem_demo_kullanici.to_owned(),
                comm: "blender".to_owned(),
                ad: "Blender".to_owned(),
                simge: Some("blender".to_owned()),
                uygulama_mi: true,
                cpu_yuzde: dalga(2.1, 14.0, 22.0),
                ram_bayt: 2_380 * mib,
                disk_okuma_bayt_sn: Some(4_800_000),
                disk_yazma_bayt_sn: Some(920_000),
            },
            bekleme_ms_sn: Some(dalga(2.4, 8.5, 16.0) as f64),
        },
        PencereIslem {
            bilgi: IslemBilgisi {
                pid: 2140,
                baslangic_zamani: 3_100,
                uid,
                kullanici: m.islem_demo_kullanici.to_owned(),
                comm: "gnome-shell".to_owned(),
                ad: "gnome-shell".to_owned(),
                simge: None,
                uygulama_mi: false,
                cpu_yuzde: dalga(0.7, 1.5, 3.2),
                ram_bayt: 410 * mib,
                disk_okuma_bayt_sn: Some(0),
                disk_yazma_bayt_sn: Some(12_000),
            },
            bekleme_ms_sn: Some(dalga(0.9, 0.6, 1.5) as f64),
        },
        PencereIslem {
            bilgi: IslemBilgisi {
                pid: 1842,
                baslangic_zamani: 2_800,
                uid,
                kullanici: m.islem_demo_kullanici.to_owned(),
                comm: "pipewire".to_owned(),
                ad: "pipewire".to_owned(),
                simge: None,
                uygulama_mi: false,
                cpu_yuzde: dalga(1.9, 0.3, 0.9),
                ram_bayt: 42 * mib,
                disk_okuma_bayt_sn: Some(0),
                disk_yazma_bayt_sn: Some(0),
            },
            bekleme_ms_sn: Some(dalga(1.7, 0.1, 0.4) as f64),
        },
        PencereIslem {
            bilgi: IslemBilgisi {
                pid: 1,
                baslangic_zamani: 1,
                uid: 0,
                kullanici: "root".to_owned(),
                comm: "systemd".to_owned(),
                ad: "systemd".to_owned(),
                simge: None,
                uygulama_mi: false,
                cpu_yuzde: 0.1,
                ram_bayt: 14 * mib,
                disk_okuma_bayt_sn: None,
                disk_yazma_bayt_sn: None,
            },
            bekleme_ms_sn: None,
        },
    ]
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn schedstat_ayristirma_gecerli_ve_bozuk() {
        assert_eq!(
            schedstat_bekleme_ns_ayristir("123456789 45000000 321\n"),
            Some(45_000_000)
        );
        assert_eq!(schedstat_bekleme_ns_ayristir("0 0 0"), Some(0));
        assert_eq!(schedstat_bekleme_ns_ayristir("12345"), None);
        assert_eq!(schedstat_bekleme_ns_ayristir("12345 abc 1"), None);
        assert_eq!(schedstat_bekleme_ns_ayristir(""), None);
    }

    #[test]
    fn bekleme_farki_normal_geri_gidis_ve_sifir_sure() {
        // 2 saniyede 50 ms (50_000_000 ns) bekleme = 25,0 ms/sn
        let v = bekleme_ms_sn_hesapla(10_000_000, 60_000_000, 2_000_000_000).unwrap();
        assert!((v - 25.0).abs() < 1e-6);

        // Sayaç geri giderse None
        assert_eq!(bekleme_ms_sn_hesapla(60_000_000, 50_000_000, 2_000_000_000), None);
        // Geçen süre sıfırsa None
        assert_eq!(bekleme_ms_sn_hesapla(10_000_000, 20_000_000, 0), None);
    }

    #[test]
    fn takipci_ilk_ornek_pid_yeniden_kullanimi_ve_temizleme() {
        let mut t = BeklemeTakipcisi::yeni();
        let t0 = Instant::now();
        let t1 = t0 + Duration::from_secs(2);
        let t2 = t1 + Duration::from_secs(2);

        // İlk örnekte fark yok -> None
        assert_eq!(t.olc(42, 100, Some(10_000_000), t0), None);

        // İkinci örnekte 40 ms / 2 sn = 20 ms/sn
        let v = t.olc(42, 100, Some(50_000_000), t1).unwrap();
        assert!((v - 20.0).abs() < 1e-6);

        // Aynı PID farklı başlangıç zamanı -> PID yeniden kullanımı, ilk örnek gibi None
        assert_eq!(t.olc(42, 200, Some(70_000_000), t2), None);

        // Okunamazsa (None) kayıt silinir ve None döner
        assert_eq!(t.olc(42, 100, None, t2), None);

        // Temizleme sonrası bayat fark üretilmez
        t.temizle();
        assert_eq!(t.olc(42, 200, Some(90_000_000), t2 + Duration::from_secs(2)), None);
    }

    #[test]
    fn demo_listesinde_deger_ve_yok_satiri_bulunur() {
        let liste = demo_islemler(1, 1000, Dil::Tr);
        assert!(liste.iter().any(|i| i.bekleme_ms_sn.is_some()));
        assert!(liste.iter().any(|i| i.bekleme_ms_sn.is_none()));
    }
}
