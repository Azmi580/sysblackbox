//! Disk sağlığı (SMART / UDisks2) çekirdeği (GTK'sız): durum -> cümle kararı,
//! çalışma süresi biçimi, aygıt adıyla güvenli sonuç eşleme, demo verisi ve
//! arka plan D-Bus okuyucu iş parçacığı.

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use kaynaklar::dbus::DbusHatasi;
use kaynaklar::disk_sagligi::{DiskSagligi, DiskSagligiOkuyucu, Smart};
use ortak::metin::{doldur, Metin};

use crate::renk::Durum;

/// Disk sağlığı seyrek yenileme aralığı (10 dakika).
const YENILEME_ARALIGI: Duration = Duration::from_secs(600);

/// Tek bir disk için sağlık okuma durumu.
#[derive(Debug, Clone, PartialEq)]
pub enum SaglikDurumu {
    Okunuyor,
    Sonuc(Result<DiskSagligi, DbusHatasi>),
}

/// Durumdan türetilen arayüz kararı: cümle + önem seviyesi (yalnız renkle değil metinle).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaglikKarari {
    Okunuyor,
    NvmeBilgiYok,
    BilgiYok,
    SmartKapali,
    HenuzOkunmadi,
    BozuluyorUyarisi,
    BozukSektorVar(u64),
    BozukSektorYok,
    SektorBilgisiEksik,
    Hata(DbusHatasi),
}

impl SaglikKarari {
    pub fn cumle(&self, m: &'static Metin) -> String {
        match self {
            SaglikKarari::Okunuyor => m.disk_saglik_okunuyor.to_owned(),
            SaglikKarari::NvmeBilgiYok => m.disk_saglik_nvme_yok.to_owned(),
            SaglikKarari::BilgiYok => m.disk_saglik_bilgi_yok.to_owned(),
            SaglikKarari::SmartKapali => m.disk_saglik_kapali.to_owned(),
            SaglikKarari::HenuzOkunmadi => m.disk_saglik_henuz_okunmadi.to_owned(),
            SaglikKarari::BozuluyorUyarisi => m.disk_saglik_bozuluyor.to_owned(),
            SaglikKarari::BozukSektorVar(n) => {
                doldur(m.disk_saglik_bozuk_var, &[("adet", &n.to_string())])
            }
            SaglikKarari::BozukSektorYok => m.disk_saglik_bozuk_yok.to_owned(),
            SaglikKarari::SektorBilgisiEksik => m.disk_saglik_sektor_eksik.to_owned(),
            SaglikKarari::Hata(DbusHatasi::ServisYok) => m.disk_saglik_hata_servis.to_owned(),
            SaglikKarari::Hata(DbusHatasi::IzinYok) => m.disk_saglik_hata_izin.to_owned(),
            SaglikKarari::Hata(DbusHatasi::Yok) => m.disk_saglik_hata_yok.to_owned(),
            SaglikKarari::Hata(DbusHatasi::Diger) => m.disk_saglik_hata_diger.to_owned(),
        }
    }

    pub fn onem(&self) -> Option<Durum> {
        match self {
            SaglikKarari::BozuluyorUyarisi => Some(Durum::Kritik),
            SaglikKarari::BozukSektorVar(_) => Some(Durum::Uyari),
            SaglikKarari::BozukSektorYok => Some(Durum::Normal),
            SaglikKarari::Okunuyor
            | SaglikKarari::NvmeBilgiYok
            | SaglikKarari::BilgiYok
            | SaglikKarari::SmartKapali
            | SaglikKarari::HenuzOkunmadi
            | SaglikKarari::SektorBilgisiEksik
            | SaglikKarari::Hata(_) => None,
        }
    }
}

/// Aygıt adı ve okuma sonucundan sakin, garanti vermeyen sonuç kararını çıkarır.
pub fn saglik_karari(disk_adi: &str, durum: &SaglikDurumu) -> SaglikKarari {
    match durum {
        SaglikDurumu::Okunuyor => SaglikKarari::Okunuyor,
        SaglikDurumu::Sonuc(Err(h)) => SaglikKarari::Hata(*h),
        SaglikDurumu::Sonuc(Ok(DiskSagligi::BilgiYok)) => {
            if disk_adi.starts_with("nvme") {
                SaglikKarari::NvmeBilgiYok
            } else {
                SaglikKarari::BilgiYok
            }
        }
        SaglikDurumu::Sonuc(Ok(DiskSagligi::Smart(s))) => {
            if !s.acik {
                SaglikKarari::SmartKapali
            } else if s.okunma_sn.is_none() {
                SaglikKarari::HenuzOkunmadi
            } else if s.bozuluyor == Some(true) {
                SaglikKarari::BozuluyorUyarisi
            } else if let Some(n) = s.bozuk_sektor.filter(|&n| n > 0) {
                SaglikKarari::BozukSektorVar(n)
            } else if s.bozuk_sektor == Some(0) {
                SaglikKarari::BozukSektorYok
            } else {
                SaglikKarari::SektorBilgisiEksik
            }
        }
    }
}

/// Çalışma süresini saat ve (büyükse) gün/yıl karşılığıyla biçimler.
pub fn calisma_suresi_bicimle(sn: u64, m: &'static Metin) -> String {
    let saat = sn / 3600;
    if saat == 0 {
        return m.disk_saglik_bir_saatten_az.to_owned();
    }
    let saat_s = saat.to_string();
    const SAAT_YIL: u64 = 365 * 24;
    if saat < 24 {
        doldur(m.disk_saglik_saat_kisa, &[("saat", &saat_s)])
    } else if saat < SAAT_YIL {
        let gun = saat / 24;
        doldur(
            m.disk_saglik_saat_gun,
            &[("saat", &saat_s), ("gun", &gun.to_string())],
        )
    } else {
        let yil = saat / SAAT_YIL;
        let gun = (saat % SAAT_YIL) / 24;
        if gun == 0 {
            doldur(
                m.disk_saglik_saat_yil,
                &[("saat", &saat_s), ("yil", &yil.to_string())],
            )
        } else {
            doldur(
                m.disk_saglik_saat_yil_gun,
                &[
                    ("saat", &saat_s),
                    ("yil", &yil.to_string()),
                    ("gun", &gun.to_string()),
                ],
            )
        }
    }
}

/// Aygıt adına bağlı sağlık deposu: disk takılıp çıkarıldığında eski sonuç başka diske geçmez.
#[derive(Debug, Default)]
pub struct DiskSaglikDeposu {
    nesil: u64,
    aktif_diskler: Vec<String>,
    sonuclar: HashMap<String, SaglikDurumu>,
}

impl DiskSaglikDeposu {
    pub fn yeni() -> Self {
        Self::default()
    }

    pub fn nesil(&self) -> u64 {
        self.nesil
    }

    /// Disk listesi değiştiyse depoyu temizleyip yeni nesil üretir ve `true` döner.
    ///
    /// Aynı aygıt adı başka fiziksel diske geçmiş olabileceğinden liste değişiminde
    /// çıkarılan disklerin sonuçları silinir, yeni eklenenler `Okunuyor` yapılır.
    pub fn disk_listesi_guncelle(&mut self, yeni_diskler: &[String]) -> bool {
        if self.aktif_diskler == yeni_diskler {
            return false;
        }
        self.nesil = self.nesil.wrapping_add(1);
        let yeni_kume: HashSet<&str> = yeni_diskler.iter().map(String::as_str).collect();
        self.sonuclar.retain(|ad, _| yeni_kume.contains(ad.as_str()));
        for ad in yeni_diskler {
            self.sonuclar
                .entry(ad.clone())
                .or_insert(SaglikDurumu::Okunuyor);
        }
        self.aktif_diskler = yeni_diskler.to_vec();
        true
    }

    /// Yalnız geçerli nesilden ve hâlâ aktif olan disk adına ait yanıtı kabul eder.
    pub fn sonucu_uygula(
        &mut self,
        nesil: u64,
        ad: &str,
        sonuc: Result<DiskSagligi, DbusHatasi>,
    ) -> bool {
        if nesil != self.nesil || !self.sonuclar.contains_key(ad) {
            return false;
        }
        self.sonuclar
            .insert(ad.to_owned(), SaglikDurumu::Sonuc(sonuc));
        true
    }

    pub fn durum(&self, ad: &str) -> &SaglikDurumu {
        self.sonuclar.get(ad).unwrap_or(&SaglikDurumu::Okunuyor)
    }
}

/// `--demo` ve `--demo-sorun` için belirlenimli disk sağlığı üretir; D-Bus'a dokunmaz.
pub fn demo_disk_sagligi(ad: &str, sorun: bool) -> Result<DiskSagligi, DbusHatasi> {
    if ad.starts_with("nvme") {
        return Ok(DiskSagligi::BilgiYok);
    }
    let simdi_sn = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(1_700_000_000);
    Ok(DiskSagligi::Smart(Smart {
        acik: true,
        bozuluyor: Some(false),
        bozuk_sektor: Some(if sorun { 8 } else { 0 }),
        calisma_sn: Some(11_420 * 3600),
        sicaklik_c: Some(if sorun { 41.0 } else { 36.0 }),
        okunma_sn: Some(simdi_sn.saturating_sub(600)),
    }))
}

/// Arka plan D-Bus iş parçacığından gelen tek disk sonucu.
pub struct SaglikYaniti {
    pub nesil: u64,
    pub ad: String,
    pub sonuc: Result<DiskSagligi, DbusHatasi>,
}

struct PaylasilanIstek {
    gorunur: bool,
    kapat: bool,
    hemen_oku: bool,
    nesil: u64,
    diskler: Vec<String>,
}

pub struct DiskSagligiKolu {
    kontrol: Arc<(Mutex<PaylasilanIstek>, Condvar)>,
}

impl DiskSagligiKolu {
    pub fn gorunurluk_ayarla(&self, gorunur: bool) {
        let mut d = self.kontrol.0.lock().unwrap_or_else(|e| e.into_inner());
        let acildi = gorunur && !d.gorunur;
        d.gorunur = gorunur;
        if acildi && !d.diskler.is_empty() {
            d.hemen_oku = true;
            self.kontrol.1.notify_one();
        }
    }

    pub fn diskleri_bildir(&self, nesil: u64, diskler: Vec<String>) {
        let mut d = self.kontrol.0.lock().unwrap_or_else(|e| e.into_inner());
        d.nesil = nesil;
        d.diskler = diskler;
        if d.gorunur && !d.diskler.is_empty() {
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

/// UDisks2 çağrılarını arayüz iş parçacığı dışında yapan arka plan iş parçacığını başlatır.
pub fn arka_plan_baslat() -> Result<(DiskSagligiKolu, Receiver<SaglikYaniti>), String> {
    let (tx, rx) = mpsc::sync_channel::<SaglikYaniti>(16);
    let kontrol = Arc::new((
        Mutex::new(PaylasilanIstek {
            gorunur: false,
            kapat: false,
            hemen_oku: false,
            nesil: 0,
            diskler: Vec::new(),
        }),
        Condvar::new(),
    ));
    let k = kontrol.clone();

    thread::Builder::new()
        .name("disk-sagligi".to_owned())
        .spawn(move || {
            let mut okuyucu: Option<DiskSagligiOkuyucu> = None;

            loop {
                let (nesil, diskler) = {
                    let mut d = k.0.lock().unwrap_or_else(|e| e.into_inner());
                    loop {
                        if d.kapat {
                            return;
                        }
                        if d.gorunur && d.hemen_oku && !d.diskler.is_empty() {
                            d.hemen_oku = false;
                            break (d.nesil, d.diskler.clone());
                        }
                        if d.gorunur && !d.diskler.is_empty() {
                            let (yeni_d, zaman_asimi) = k
                                .1
                                .wait_timeout_while(d, YENILEME_ARALIGI, |st| {
                                    !st.kapat && !st.hemen_oku && st.gorunur
                                })
                                .unwrap_or_else(|e| e.into_inner());
                            d = yeni_d;
                            if d.kapat {
                                return;
                            }
                            if zaman_asimi.timed_out() && d.gorunur && !d.diskler.is_empty() {
                                break (d.nesil, d.diskler.clone());
                            }
                        } else {
                            d = k
                                .1
                                .wait_while(d, |st| !st.kapat && !(st.gorunur && !st.diskler.is_empty()))
                                .unwrap_or_else(|e| e.into_inner());
                        }
                    }
                };

                if okuyucu.is_none() {
                    match DiskSagligiOkuyucu::yeni() {
                        Ok(o) => okuyucu = Some(o),
                        Err(h) => {
                            for ad in diskler {
                                if tx
                                    .send(SaglikYaniti {
                                        nesil,
                                        ad,
                                        sonuc: Err(h),
                                    })
                                    .is_err()
                                {
                                    return;
                                }
                            }
                            continue;
                        }
                    }
                }

                for ad in diskler {
                    let iptal = {
                        let d = k.0.lock().unwrap_or_else(|e| e.into_inner());
                        d.kapat || d.nesil != nesil
                    };
                    if iptal {
                        break;
                    }
                    let sonuc = match okuyucu.as_ref() {
                        Some(o) => o.oku(&ad),
                        None => Err(DbusHatasi::ServisYok),
                    };
                    if matches!(sonuc, Err(DbusHatasi::ServisYok)) {
                        okuyucu = None;
                    }
                    if tx
                        .send(SaglikYaniti { nesil, ad, sonuc })
                        .is_err()
                    {
                        return;
                    }
                }
            }
        })
        .map_err(|e| e.to_string())?;

    Ok((DiskSagligiKolu { kontrol }, rx))
}

#[cfg(test)]
mod testler {
    use super::*;
    use ortak::metin::{metin, Dil};

    #[test]
    fn durumdan_karar_ve_cumle_secimi() {
        let tr = metin(Dil::Tr);
        let en = metin(Dil::En);

        assert_eq!(
            saglik_karari("nvme0n1", &SaglikDurumu::Sonuc(Ok(DiskSagligi::BilgiYok))),
            SaglikKarari::NvmeBilgiYok
        );
        assert_eq!(
            saglik_karari("sda", &SaglikDurumu::Sonuc(Ok(DiskSagligi::BilgiYok))),
            SaglikKarari::BilgiYok
        );
        assert_eq!(
            saglik_karari(
                "sda",
                &SaglikDurumu::Sonuc(Ok(DiskSagligi::Smart(Smart {
                    acik: false,
                    ..Smart::default()
                })))
            ),
            SaglikKarari::SmartKapali
        );
        assert_eq!(
            saglik_karari(
                "sda",
                &SaglikDurumu::Sonuc(Ok(DiskSagligi::Smart(Smart {
                    acik: true,
                    okunma_sn: None,
                    ..Smart::default()
                })))
            ),
            SaglikKarari::HenuzOkunmadi
        );

        let bozuk = saglik_karari(
            "sda",
            &SaglikDurumu::Sonuc(Ok(DiskSagligi::Smart(Smart {
                acik: true,
                bozuluyor: Some(false),
                bozuk_sektor: Some(8),
                okunma_sn: Some(1_700_000_000),
                ..Smart::default()
            }))),
        );
        assert_eq!(bozuk, SaglikKarari::BozukSektorVar(8));
        assert!(bozuk.cumle(tr).contains("8"));
        assert!(bozuk.cumle(en).contains("8"));

        let bozuluyor = saglik_karari(
            "sda",
            &SaglikDurumu::Sonuc(Ok(DiskSagligi::Smart(Smart {
                acik: true,
                bozuluyor: Some(true),
                bozuk_sektor: Some(0),
                okunma_sn: Some(1_700_000_000),
                ..Smart::default()
            }))),
        );
        assert_eq!(bozuluyor, SaglikKarari::BozuluyorUyarisi);
        assert_eq!(bozuluyor.onem(), Some(Durum::Kritik));

        let sifir = saglik_karari(
            "sda",
            &SaglikDurumu::Sonuc(Ok(DiskSagligi::Smart(Smart {
                acik: true,
                bozuluyor: Some(false),
                bozuk_sektor: Some(0),
                okunma_sn: Some(1_700_000_000),
                ..Smart::default()
            }))),
        );
        assert_eq!(sifir, SaglikKarari::BozukSektorYok);
        assert!(!sifir.cumle(tr).to_lowercase().contains("sağlam"));

        assert_eq!(
            saglik_karari("sda", &SaglikDurumu::Sonuc(Err(DbusHatasi::ServisYok))),
            SaglikKarari::Hata(DbusHatasi::ServisYok)
        );
    }

    #[test]
    fn calisma_suresi_bicimi_iki_dilde() {
        let tr = metin(Dil::Tr);
        let en = metin(Dil::En);

        assert_eq!(calisma_suresi_bicimle(1800, tr), "1 saatten az");
        assert_eq!(calisma_suresi_bicimle(1800, en), "Less than 1 h");

        assert_eq!(calisma_suresi_bicimle(5 * 3600, tr), "5 sa");
        assert_eq!(calisma_suresi_bicimle(5 * 3600, en), "5 h");

        assert_eq!(calisma_suresi_bicimle(72 * 3600, tr), "72 sa (3 gün)");
        assert_eq!(calisma_suresi_bicimle(72 * 3600, en), "72 h (3 d)");

        assert_eq!(
            calisma_suresi_bicimle(10_000 * 3600, tr),
            "10000 sa (1 yıl 51 gün)"
        );
        assert_eq!(
            calisma_suresi_bicimle(10_000 * 3600, en),
            "10000 h (1 yr 51 d)"
        );

        assert_eq!(calisma_suresi_bicimle(365 * 24 * 3600, tr), "8760 sa (1 yıl)");
        assert_eq!(calisma_suresi_bicimle(365 * 24 * 3600, en), "8760 h (1 yr)");
    }

    #[test]
    fn disk_listesi_degisince_eski_sonuc_baska_diske_gecmez() {
        let mut depo = DiskSaglikDeposu::yeni();
        assert!(depo.disk_listesi_guncelle(&["sda".to_owned(), "sdb".to_owned()]));
        let nesil1 = depo.nesil();

        let bozuk_sonuc = Ok(DiskSagligi::Smart(Smart {
            acik: true,
            bozuk_sektor: Some(12),
            okunma_sn: Some(1_700_000_000),
            ..Smart::default()
        }));
        assert!(depo.sonucu_uygula(nesil1, "sdb", bozuk_sonuc.clone()));
        assert_eq!(depo.durum("sdb"), &SaglikDurumu::Sonuc(bozuk_sonuc.clone()));

        // sdb çıkarıldı, sdc takıldı -> sdb sonucu silinir, sdc Okunuyor başlar.
        assert!(depo.disk_listesi_guncelle(&["sda".to_owned(), "sdc".to_owned()]));
        let nesil2 = depo.nesil();
        assert_ne!(nesil1, nesil2);
        assert_eq!(depo.durum("sdc"), &SaglikDurumu::Okunuyor);
        // Eski nesilden gelen geç yanıt reddedilir.
        assert!(!depo.sonucu_uygula(nesil1, "sdc", bozuk_sonuc.clone()));
        assert!(!depo.sonucu_uygula(nesil1, "sdb", bozuk_sonuc.clone()));
        assert_eq!(depo.durum("sdc"), &SaglikDurumu::Okunuyor);

        // Yeni bir sdb takılsa bile eski bozuk sonucunu devralmaz.
        assert!(depo.disk_listesi_guncelle(&["sda".to_owned(), "sdb".to_owned()]));
        assert_eq!(depo.durum("sdb"), &SaglikDurumu::Okunuyor);
    }
}
