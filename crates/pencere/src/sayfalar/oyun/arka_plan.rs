//! Oyun sayfası arka plan iş parçacığı:
//! MangoHud sürüm kontrolü, 500 ms `Izleyici::yokla` döngüsü, sınırlı canlı tampon,
//! saniyede en çok 1 istatistik/grafik hesabı, kara kutu eşleştirmeli oyun raporu,
//! güvenli klasör oluşturma (0700) ve `*.csv` silme.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use ortak::ayar::Ayar;
use ortak::kayit::{kayit_klasoru, oku as kara_kutu_oku, Katman};
use ortak::metin::{doldur, Metin};
use oyun::istatistik::{istatistik, takilmalar, TakilmaAyari};
use oyun::izleyici::{kayit_oku, Durum as IzleyiciDurumu, Izleyici, Sinir};
use oyun::rapor::rapor;
use oyun::yonerge::{mangohud_durumu, Baslatma, MangoHud};

use crate::oyun_durum::{
    grafik_serileri_hazirla, kayitlari_say, kayitlari_sil, kayittan_sistem_ornegi, klasor_hazirla,
    oyun_kayit_klasoru, rapor_ayari_olustur, yol_hatasi_metni, CanliGrafikVeri, CanliOrnekTamponu,
    CanliOyunOzeti, HazirOyunRaporu, KayitOzeti, EN_COK_CANLI_ORNEK, GRAFIK_PENCERE_NS,
    GRAFIK_SUTUN, KAYIT_GECIKME_SN,
};

const YOKLAMA_ARALIGI: Duration = Duration::from_millis(500);
const ISTATISTIK_ARALIGI: Duration = Duration::from_secs(1);

pub enum OyunKomutu {
    Gorunur(bool),
    YenidenBak,
    KomutHazirla { steam: bool },
    KayitlariSil,
    Kapat,
}

pub enum OyunOlayi {
    MangoHudDurumu(MangoHud),
    Canli(CanliOyunOzeti),
    RaporHazir(Option<HazirOyunRaporu>),
    KayitOzeti(KayitOzeti),
    KomutSonucu(Result<String, String>),
    SilmeSonucu(Result<usize, String>),
}

pub struct OyunArkaPlanKolu {
    komut_tx: SyncSender<OyunKomutu>,
    uyandir: Arc<(Mutex<bool>, Condvar)>,
}

impl OyunArkaPlanKolu {
    pub fn gonder(&self, komut: OyunKomutu) {
        let _ = self.komut_tx.try_send(komut);
        let mut u = self.uyandir.0.lock().unwrap_or_else(|e| e.into_inner());
        *u = true;
        self.uyandir.1.notify_one();
    }
}

pub fn baslat(
    ayar: Ayar,
    m: &'static Metin,
) -> Result<(OyunArkaPlanKolu, Receiver<OyunOlayi>), String> {
    let (komut_tx, komut_rx) = mpsc::sync_channel::<OyunKomutu>(16);
    let (olay_tx, olay_rx) = mpsc::sync_channel::<OyunOlayi>(16);
    let uyandir = Arc::new((Mutex::new(false), Condvar::new()));
    let u_k = uyandir.clone();

    thread::Builder::new()
        .name("oyun-izleyici".to_owned())
        .spawn(move || {
            let mut gorunur = false;
            let mut izleyici: Option<Izleyici> = None;
            let mut tampon = CanliOrnekTamponu::yeni(EN_COK_CANLI_ORNEK);
            let mut son_durum = IzleyiciDurumu::KayitYok;
            let mut son_oyun: Option<String> = None;
            let mut son_raporlanan: Option<PathBuf> = None;
            let mut son_hesap: Option<Instant> = None;
            let mut degisti = false;

            // Açılışta bir kez MangoHud durumu ve mevcut kayıt/son rapor kontrol edilir.
            let mh = mangohud_durumu();
            if !olay_gonder(&olay_tx, OyunOlayi::MangoHudDurumu(mh)) {
                return;
            }
            if let Some(klasor) = oyun_kayit_klasoru() {
                if !olay_gonder(&olay_tx, OyunOlayi::KayitOzeti(kayitlari_say(&klasor))) {
                    return;
                }
                if klasor.is_dir() {
                    let mut ilk_izleyici = Izleyici::yeni(&klasor, Sinir::default());
                    if let Ok(y) = ilk_izleyici.yokla() {
                        if matches!(y.durum, IzleyiciDurumu::Bitti) {
                            if let Some(ref yol) = y.dosya {
                                if let Some(hazir) = rapor_hazirla(yol, &ayar) {
                                    son_raporlanan = Some(yol.clone());
                                    let _ = olay_gonder(&olay_tx, OyunOlayi::RaporHazir(Some(hazir)));
                                }
                            }
                        }
                    }
                    izleyici = Some(ilk_izleyici);
                }
            }

            loop {
                // Önce bekleyen komutları tüket
                loop {
                    match komut_rx.try_recv() {
                        Ok(OyunKomutu::Kapat) => return,
                        Ok(OyunKomutu::Gorunur(g)) => {
                            gorunur = g;
                            if gorunur {
                                if let Some(klasor) = oyun_kayit_klasoru() {
                                    let _ = olay_gonder(
                                        &olay_tx,
                                        OyunOlayi::KayitOzeti(kayitlari_say(&klasor)),
                                    );
                                    if izleyici.is_none() && klasor.is_dir() {
                                        izleyici = Some(Izleyici::yeni(&klasor, Sinir::default()));
                                    }
                                }
                                degisti = true;
                            }
                        }
                        Ok(OyunKomutu::YenidenBak) => {
                            let mh = mangohud_durumu();
                            if !olay_gonder(&olay_tx, OyunOlayi::MangoHudDurumu(mh)) {
                                return;
                            }
                        }
                        Ok(OyunKomutu::KomutHazirla { steam }) => {
                            let sonuc = komut_hazirla(steam, m);
                            if sonuc.is_ok() {
                                if let Some(klasor) = oyun_kayit_klasoru() {
                                    if izleyici.is_none() && klasor.is_dir() {
                                        izleyici = Some(Izleyici::yeni(&klasor, Sinir::default()));
                                    }
                                }
                            }
                            if !olay_gonder(&olay_tx, OyunOlayi::KomutSonucu(sonuc)) {
                                return;
                            }
                        }
                        Ok(OyunKomutu::KayitlariSil) => {
                            let sonuc = match oyun_kayit_klasoru() {
                                Some(klasor) => match kayitlari_sil(&klasor) {
                                    Ok(n) => {
                                        tampon.temizle();
                                        son_durum = IzleyiciDurumu::KayitYok;
                                        son_oyun = None;
                                        son_raporlanan = None;
                                        izleyici = Some(Izleyici::yeni(&klasor, Sinir::default()));
                                        let _ = olay_gonder(
                                            &olay_tx,
                                            OyunOlayi::KayitOzeti(kayitlari_say(&klasor)),
                                        );
                                        let _ =
                                            olay_gonder(&olay_tx, OyunOlayi::RaporHazir(None));
                                        let _ = olay_gonder(
                                            &olay_tx,
                                            OyunOlayi::Canli(CanliOyunOzeti {
                                                durum: IzleyiciDurumu::KayitYok,
                                                oyun_adi: None,
                                                anlik_fps: None,
                                                istatistik: None,
                                                takilma_sayisi: 0,
                                                grafik: CanliGrafikVeri::default(),
                                            }),
                                        );
                                        Ok(n)
                                    }
                                    Err(e) => Err(doldur(
                                        m.oyun_sil_hata,
                                        &[("hata", &e.to_string())],
                                    )),
                                },
                                None => Err(doldur(
                                    m.oyun_sil_hata,
                                    &[("hata", m.oyun_yol_mutlak_degil)],
                                )),
                            };
                            if !olay_gonder(&olay_tx, OyunOlayi::SilmeSonucu(sonuc)) {
                                return;
                            }
                        }
                        Err(mpsc::TryRecvError::Empty) => break,
                        Err(mpsc::TryRecvError::Disconnected) => return,
                    }
                }

                if !gorunur {
                    let mut u = u_k.0.lock().unwrap_or_else(|e| e.into_inner());
                    while !*u {
                        u = u_k.1.wait(u).unwrap_or_else(|e| e.into_inner());
                    }
                    *u = false;
                    continue;
                }

                // Sayfa görünürken klasörü izle (klasör sonradan oluşturulmuş olabilir)
                if izleyici.is_none() {
                    if let Some(klasor) = oyun_kayit_klasoru() {
                        if klasor.is_dir() {
                            izleyici = Some(Izleyici::yeni(&klasor, Sinir::default()));
                        }
                    }
                }

                let mut devami_var = false;
                let mut son_rapor_ozet: Option<(oyun::istatistik::Istatistik, usize)> = None;
                let mut hemen_gonder = false;
                if let Some(ref mut iz) = izleyici {
                    match iz.yokla() {
                        Ok(y) => {
                            if y.yeni_kayit {
                                tampon.temizle();
                                degisti = true;
                                if let Some(klasor) = oyun_kayit_klasoru() {
                                    let _ = olay_gonder(
                                        &olay_tx,
                                        OyunOlayi::KayitOzeti(kayitlari_say(&klasor)),
                                    );
                                }
                            }
                            if !y.ornekler.is_empty() {
                                tampon.ekle_dilim(&y.ornekler);
                                degisti = true;
                            }
                            if y.durum != son_durum || y.oyun != son_oyun {
                                son_durum = y.durum;
                                son_oyun = y.oyun.clone();
                                degisti = true;
                            }
                            devami_var = y.devami_var;

                            // Oyun bittiğinde raporu arka planda kara kutuyla eşleştirip hazırla;
                            // üst kartın rapordaki sayılarla birebir tutması için son özeti hemen yolla.
                            if matches!(y.durum, IzleyiciDurumu::Bitti) && !y.devami_var {
                                hemen_gonder = true;
                                if let Some(ref yol) = y.dosya {
                                    if son_raporlanan.as_ref() != Some(yol) {
                                        son_raporlanan = Some(yol.clone());
                                        let hazir = rapor_hazirla(yol, &ayar);
                                        if let Some(ref h) = hazir {
                                            son_rapor_ozet = Some((
                                                h.rapor.istatistik.clone(),
                                                h.rapor.takilmalar.len(),
                                            ));
                                        }
                                        let _ = olay_gonder(
                                            &olay_tx,
                                            OyunOlayi::RaporHazir(hazir),
                                        );
                                        if let Some(klasor) = oyun_kayit_klasoru() {
                                            let _ = olay_gonder(
                                                &olay_tx,
                                                OyunOlayi::KayitOzeti(kayitlari_say(&klasor)),
                                            );
                                        }
                                    }
                                }
                            }
                        }
                        Err(_) => {
                            izleyici = None;
                        }
                    }
                }

                // Canlıyken saniyede en çok bir kez; kayıt bittiğinde son karelerle hemen hesaplanır.
                let zaman_uygun =
                    hemen_gonder || son_hesap.is_none_or(|t| t.elapsed() >= ISTATISTIK_ARALIGI);
                if (degisti || son_rapor_ozet.is_some()) && !devami_var && zaman_uygun {
                    degisti = false;
                    son_hesap = Some(Instant::now());
                    let dilim = tampon.dilim();
                    let (ist, tak) = match son_rapor_ozet {
                        Some((r_ist, r_tak)) => (Some(r_ist), r_tak),
                        None => (
                            istatistik(dilim),
                            takilmalar(dilim, &TakilmaAyari::default()).len(),
                        ),
                    };
                    let grafik = grafik_serileri_hazirla(dilim, GRAFIK_PENCERE_NS, GRAFIK_SUTUN);
                    let anlik_fps = tampon.son_ornek().map(|o| o.fps());
                    let ozet = CanliOyunOzeti {
                        durum: son_durum,
                        oyun_adi: son_oyun.clone(),
                        anlik_fps,
                        istatistik: ist,
                        takilma_sayisi: tak,
                        grafik,
                    };
                    if matches!(
                        olay_tx.try_send(OyunOlayi::Canli(ozet)),
                        Err(TrySendError::Disconnected(_))
                    ) {
                        return;
                    }
                }

                if devami_var {
                    continue;
                }

                let mut u = u_k.0.lock().unwrap_or_else(|e| e.into_inner());
                if !*u {
                    let (yeni_u, _) = u_k
                        .1
                        .wait_timeout(u, YOKLAMA_ARALIGI)
                        .unwrap_or_else(|e| e.into_inner());
                    u = yeni_u;
                }
                *u = false;
            }
        })
        .map_err(|e| e.to_string())?;

    Ok((OyunArkaPlanKolu { komut_tx, uyandir }, olay_rx))
}

fn olay_gonder(tx: &SyncSender<OyunOlayi>, olay: OyunOlayi) -> bool {
    tx.send(olay).is_ok()
}

fn komut_hazirla(steam: bool, m: &'static Metin) -> Result<String, String> {
    let klasor = oyun_kayit_klasoru().ok_or_else(|| m.oyun_yol_mutlak_degil.to_owned())?;
    klasor_hazirla(&klasor).map_err(|h| h.metin(m))?;
    let baslatma = Baslatma::yeni(&klasor, KAYIT_GECIKME_SN)
        .map_err(|h| yol_hatasi_metni(h, m).to_owned())?;
    if steam {
        baslatma
            .steam()
            .ok_or_else(|| m.oyun_steam_yuzde_neden.to_owned())
    } else {
        Ok(baslatma.kabuk(&[]))
    }
}

fn rapor_hazirla(yol: &std::path::Path, ayar: &Ayar) -> Option<HazirOyunRaporu> {
    let kayit = kayit_oku(yol, &Sinir::default()).ok()?;
    let r_ayar = rapor_ayari_olustur(ayar.kara_kutu.ayrinti_araligi_sn);
    let mut sistem = Vec::new();
    let mut sistem_kaydi_var = false;

    if ayar.kara_kutu.acik {
        if let (Some(kk_klasor), Some(oturum)) = (
            kayit_klasoru(),
            oyun::rapor::oturum(&kayit.ornekler, kayit.baslangic_ms),
        ) {
            if let (Some(bas), Some(son)) = (oturum.baslangic_ms, oturum.bitis_ms) {
                let genis_bas = bas.saturating_sub(r_ayar.eslesme_ms);
                let genis_son = son.saturating_add(r_ayar.eslesme_ms);
                let kayitlar = kara_kutu_oku(&kk_klasor, Katman::Ayrinti, genis_bas, genis_son);
                if !kayitlar.is_empty() {
                    sistem_kaydi_var = true;
                    sistem = kayitlar.iter().map(kayittan_sistem_ornegi).collect();
                }
            }
        }
    }

    let r = rapor(&kayit, &sistem, &r_ayar)?;
    Some(HazirOyunRaporu {
        rapor: r,
        sistem_kaydi_var,
    })
}
