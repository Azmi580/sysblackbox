//! `ayar.yaml` yazma ve sınır hesaplama işlerini tek arka plan iş parçacığında sırayla yürütür.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender};
use std::thread::{self, JoinHandle};

use ortak::ayar::Ayar;

use crate::ayar_yaz::{ayar_yaz, Deger, Hata, Sonuc};
use crate::ayarlar::mantik::{dosya_durumunu_denetle, SayiSinirlari};

static ISTEK_SAYAC: AtomicU64 = AtomicU64::new(1);

enum YaziciIstek {
    SinirlariHesapla,
    DosyaDenetle,
    Yaz {
        istek_id: u64,
        bolum: &'static str,
        anahtar: &'static str,
        deger: Deger,
    },
    Bosalt(SyncSender<()>),
}

pub enum YaziciYanit {
    Sinirlar(SayiSinirlari),
    DosyaDurumu {
        ayar: Ayar,
        bozuk: Option<Hata>,
    },
    Yazildi {
        istek_id: u64,
        bolum: &'static str,
        anahtar: &'static str,
        sonuc: Result<Sonuc, Hata>,
        guncel_ayar: Ayar,
    },
}

/// Tek yazıcı iş parçacığı tutacağı.
///
/// Demo kipinde (`yol: None`) diske kesinlikle dokunulmaz; yalnız sınır hesaplama
/// arka planda çalışır.
pub struct AyarYazici {
    istek_tx: Option<Sender<YaziciIstek>>,
    yanit_rx: Receiver<YaziciYanit>,
    is_parcacigi: Option<JoinHandle<()>>,
}

impl AyarYazici {
    pub fn baslat(yol: Option<PathBuf>) -> Self {
        let (istek_tx, istek_rx) = mpsc::channel::<YaziciIstek>();
        let (yanit_tx, yanit_rx) = mpsc::channel::<YaziciYanit>();

        let is_parcacigi = thread::Builder::new()
            .name("ayar-yazici".to_owned())
            .spawn(move || yazici_dongusu(yol, istek_rx, yanit_tx))
            .ok();

        Self {
            istek_tx: Some(istek_tx),
            yanit_rx,
            is_parcacigi,
        }
    }

    pub fn sinirlari_iste(&self) {
        if let Some(ref tx) = self.istek_tx {
            let _ = tx.send(YaziciIstek::SinirlariHesapla);
        }
    }

    pub fn dosyayi_denetle(&self) {
        if let Some(ref tx) = self.istek_tx {
            let _ = tx.send(YaziciIstek::DosyaDenetle);
        }
    }

    pub fn yaz(&self, bolum: &'static str, anahtar: &'static str, deger: Deger) -> u64 {
        let istek_id = ISTEK_SAYAC.fetch_add(1, Ordering::Relaxed);
        if let Some(ref tx) = self.istek_tx {
            let _ = tx.send(YaziciIstek::Yaz {
                istek_id,
                bolum,
                anahtar,
                deger,
            });
        }
        istek_id
    }

    pub fn try_recv(&self) -> Option<YaziciYanit> {
        self.yanit_rx.try_recv().ok()
    }

    /// Kuyruğa alınmış tüm yazmalar bitene kadar bekler (ayrı iş parçacığından veya kapanışta).
    pub fn bosaltma_kanali_gonder(&self) -> Option<Receiver<()>> {
        let (tx, rx) = mpsc::sync_channel::<()>(1);
        let istek_tx = self.istek_tx.as_ref()?;
        istek_tx.send(YaziciIstek::Bosalt(tx)).ok()?;
        Some(rx)
    }

    /// Kuyruktaki tüm yazmaların diske inmesini bekleyip iş parçacığını temizce kapatır.
    pub fn kapat_ve_bekle(&mut self) {
        self.istek_tx.take();
        if let Some(handle) = self.is_parcacigi.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for AyarYazici {
    fn drop(&mut self) {
        self.kapat_ve_bekle();
    }
}

fn yazici_dongusu(
    yol: Option<PathBuf>,
    istek_rx: Receiver<YaziciIstek>,
    yanit_tx: Sender<YaziciYanit>,
) {
    let mut sinirlar_onbellek: Option<SayiSinirlari> = None;

    while let Ok(istek) = istek_rx.recv() {
        match istek {
            YaziciIstek::SinirlariHesapla => {
                let s = *sinirlar_onbellek.get_or_insert_with(SayiSinirlari::hesapla);
                let _ = yanit_tx.send(YaziciYanit::Sinirlar(s));
            }
            YaziciIstek::DosyaDenetle => {
                let (ayar, bozuk) = match yol.as_deref() {
                    Some(y) => dosya_durumunu_denetle(y),
                    None => (Ayar::metinden(""), None),
                };
                let _ = yanit_tx.send(YaziciYanit::DosyaDurumu { ayar, bozuk });
            }
            YaziciIstek::Yaz {
                istek_id,
                bolum,
                anahtar,
                deger,
            } => {
                let (sonuc, guncel_ayar) = match yol.as_deref() {
                    Some(y) => {
                        let s = ayar_yaz(y, bolum, anahtar, &deger);
                        let (ayar, _) = dosya_durumunu_denetle(y);
                        (s, ayar)
                    }
                    // Demo kipinde diske asla yazılmaz.
                    None => (Ok(Sonuc::Degismedi), Ayar::metinden("")),
                };
                let _ = yanit_tx.send(YaziciYanit::Yazildi {
                    istek_id,
                    bolum,
                    anahtar,
                    sonuc,
                    guncel_ayar,
                });
            }
            YaziciIstek::Bosalt(ack) => {
                let _ = ack.send(());
            }
        }
    }
}

#[cfg(test)]
mod testler {
    use super::*;
    use std::sync::atomic::AtomicU32;
    use std::time::{Duration, Instant};

    fn gecici_yol(ad: &str) -> (PathBuf, PathBuf) {
        static SIRA: AtomicU32 = AtomicU32::new(0);
        let no = SIRA.fetch_add(1, Ordering::Relaxed);
        let klasor =
            std::env::temp_dir().join(format!("sp-ayar-yazici-{ad}-{}-{no}", std::process::id()));
        let yol = klasor.join("sysblackbox/ayar.yaml");
        (klasor, yol)
    }

    #[test]
    fn yazici_sirayla_yazar_ve_kapanista_bekleyenleri_bosaltir() {
        let (klasor, yol) = gecici_yol("sirali");
        let mut yazici = AyarYazici::baslat(Some(yol.clone()));

        let id1 = yazici.yaz("esikler", "cpu_sicaklik_uyari_c", Deger::Sayi(72));
        let id2 = yazici.yaz("esikler", "cpu_sicaklik_uyari_c", Deger::Sayi(84));
        let id3 = yazici.yaz("esikler", "cpu_sicaklik_kritik_c", Deger::Sayi(96));
        let id4 = yazici.yaz("bildirim", "acik", Deger::Mantik(true));
        assert!(id1 < id2 && id2 < id3 && id3 < id4);

        // Kapanışta bekleyen tüm yazmalar bitene kadar beklenir, kayıp olmaz.
        yazici.kapat_ve_bekle();

        let icerik = std::fs::read_to_string(&yol).expect("ayar.yaml yazılmış olmalı");
        let okunan = Ayar::metinden(&icerik);
        assert_eq!(okunan.cpu_sicaklik_uyari_c, 84);
        assert_eq!(okunan.cpu_sicaklik_kritik_c, 96);
        assert!(okunan.bildirim.acik);

        let mut gelen_idler = Vec::new();
        while let Some(yanit) = yazici.try_recv() {
            if let YaziciYanit::Yazildi {
                istek_id, sonuc, ..
            } = yanit
            {
                assert_eq!(sonuc, Ok(Sonuc::Yazildi));
                gelen_idler.push(istek_id);
            }
        }
        assert_eq!(gelen_idler, vec![id1, id2, id3, id4]);

        let _ = std::fs::remove_dir_all(&klasor);
    }

    #[test]
    fn bosaltma_kanali_yazmalar_bitince_doner() {
        let (klasor, yol) = gecici_yol("bosalt");
        let yazici = AyarYazici::baslat(Some(yol.clone()));
        yazici.yaz("kara_kutu", "ozet_gun", Deger::Sayi(14));
        let ack = yazici.bosaltma_kanali_gonder().unwrap();
        ack.recv_timeout(Duration::from_secs(5)).unwrap();

        let okunan = Ayar::metinden(&std::fs::read_to_string(&yol).unwrap());
        assert_eq!(okunan.kara_kutu.ozet_gun, 14);
        let _ = std::fs::remove_dir_all(&klasor);
    }

    #[test]
    fn demo_kipinde_dosya_olusturulmaz() {
        let (klasor, yol) = gecici_yol("demo");
        let mut yazici = AyarYazici::baslat(None);
        yazici.sinirlari_iste();
        yazici.dosyayi_denetle();
        yazici.yaz("ust_bar", "gpu_goster", Deger::Mantik(false));
        yazici.yaz("kara_kutu", "en_cok_mb", Deger::Sayi(128));
        yazici.kapat_ve_bekle();

        assert!(!yol.exists());
        assert!(!klasor.exists());

        let bas = Instant::now();
        let mut sinir_geldi = false;
        while let Some(y) = yazici.try_recv() {
            if matches!(y, YaziciYanit::Sinirlar(_)) {
                sinir_geldi = true;
            }
        }
        assert!(sinir_geldi && bas.elapsed() < Duration::from_secs(5));
    }
}
