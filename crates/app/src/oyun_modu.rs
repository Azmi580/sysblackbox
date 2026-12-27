//! Oyun modu (geçici performans güç profili): saf durum makinesi, test edilebilir
//! arka uç arayüzü, arka plan D-Bus iş parçacığı ve Özet sayfası kart bileşeni.
//!
//! Kullanıcı anahtara basmadan `ProfilTutma::baslat` hiç çağrılmaz; açılışta otomatik
//! açma yoktur ve seçim dosyaya kaydedilmez.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::Duration;

use adw::prelude::*;
use gtk::glib;

use kaynaklar::dbus::DbusHatasi;
use kaynaklar::guc_profili::{durum_oku, Engel, Profil, ProfilDurumu, ProfilTutma, TutmaSonucu};
use ortak::metin::{doldur, metin, Dil, Metin};

use crate::sayfalar::kart_kutusu;
use crate::veri::DemoKipi;

/// Başka programlarca görülebilen kısa, kişisel bilgi içermeyen sabit neden.
const OYUN_MODU_NEDEN: &str = "Game mode";
/// Kapanışta tutmayı bırakma isteğinin tamamlanması için azami kısa bekleme.
const KAPANIS_BEKLEME: Duration = Duration::from_secs(1);

/// Testlerde gerçek D-Bus'a dokunmadan sahtelenebilen tutma sonucu.
pub enum ArkaUcTutmaSonucu<T> {
    Basladi(T),
    ZatenEtkin,
    UygunDegil(Engel),
}

/// Güç profili servisini arka plan iş parçacığı arkasında soyutlar.
pub trait GucProfiliArkaUcu: Send + 'static {
    type Tutma: Send + 'static;

    fn durum_oku(&mut self) -> Result<ProfilDurumu, DbusHatasi>;

    fn baslat(
        &mut self,
        uygulama_kimligi: &str,
        neden: &str,
        bitince: Box<dyn FnOnce() + Send>,
    ) -> Result<ArkaUcTutmaSonucu<Self::Tutma>, DbusHatasi>;

    fn birak(&mut self, tutma: Self::Tutma) -> Result<(), DbusHatasi>;
}

/// Üretimde kullanılan gerçek `power-profiles-daemon` arka ucu.
struct GercekGucProfili;

impl GucProfiliArkaUcu for GercekGucProfili {
    type Tutma = ProfilTutma;

    fn durum_oku(&mut self) -> Result<ProfilDurumu, DbusHatasi> {
        durum_oku()
    }

    fn baslat(
        &mut self,
        uygulama_kimligi: &str,
        neden: &str,
        bitince: Box<dyn FnOnce() + Send>,
    ) -> Result<ArkaUcTutmaSonucu<Self::Tutma>, DbusHatasi> {
        match ProfilTutma::baslat(uygulama_kimligi, neden, bitince)? {
            TutmaSonucu::Basladi(t) => Ok(ArkaUcTutmaSonucu::Basladi(t)),
            TutmaSonucu::ZatenEtkin => Ok(ArkaUcTutmaSonucu::ZatenEtkin),
            TutmaSonucu::UygunDegil(e) => Ok(ArkaUcTutmaSonucu::UygunDegil(e)),
        }
    }

    fn birak(&mut self, tutma: Self::Tutma) -> Result<(), DbusHatasi> {
        tutma.birak()
    }
}

/// `--demo` ve `--demo-sorun` için D-Bus'a hiç bağlanmayan sahte arka uç.
struct DemoGucProfili {
    sorun: bool,
}

impl GucProfiliArkaUcu for DemoGucProfili {
    type Tutma = ();

    fn durum_oku(&mut self) -> Result<ProfilDurumu, DbusHatasi> {
        Ok(ProfilDurumu {
            etkin: if self.sorun {
                Profil::Tasarruf
            } else {
                Profil::Dengeli
            },
            profiller: vec![Profil::Tasarruf, Profil::Dengeli, Profil::Performans],
            kisitlama: None,
            tutmalar: Vec::new(),
        })
    }

    fn baslat(
        &mut self,
        _uygulama_kimligi: &str,
        _neden: &str,
        _bitince: Box<dyn FnOnce() + Send>,
    ) -> Result<ArkaUcTutmaSonucu<Self::Tutma>, DbusHatasi> {
        if self.sorun {
            Ok(ArkaUcTutmaSonucu::UygunDegil(Engel::BaskaProfil(
                Profil::Tasarruf,
            )))
        } else {
            Ok(ArkaUcTutmaSonucu::Basladi(()))
        }
    }

    fn birak(&mut self, _tutma: Self::Tutma) -> Result<(), DbusHatasi> {
        Ok(())
    }
}

/// Arayüzde gösterilecek sade durum açıklaması (`_` kolu olmadan çevrilir).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OyunModuAciklama {
    Hazir,
    Aciliyor,
    Kapatiliyor,
    Acik,
    ZatenEtkin,
    EngelBaskaProfil(Profil),
    EngelBaskasiTutuyor,
    EngelPerformansYok,
    EngelProfilDegisti,
    DisaridanBitti,
    Hata(DbusHatasi),
}

impl OyunModuAciklama {
    pub fn cumle(&self, m: &'static Metin) -> String {
        match self {
            OyunModuAciklama::Hazir => m.oyun_modu_hazir.to_owned(),
            OyunModuAciklama::Aciliyor => m.oyun_modu_aciliyor.to_owned(),
            OyunModuAciklama::Kapatiliyor => m.oyun_modu_kapatiliyor.to_owned(),
            OyunModuAciklama::Acik => m.oyun_modu_acik.to_owned(),
            OyunModuAciklama::ZatenEtkin => m.oyun_modu_zaten_etkin.to_owned(),
            OyunModuAciklama::EngelBaskaProfil(Profil::Tasarruf) => {
                m.oyun_modu_engel_tasarruf.to_owned()
            }
            OyunModuAciklama::EngelBaskaProfil(Profil::Diger(ad)) => {
                doldur(m.oyun_modu_engel_baska_profil, &[("profil", ad)])
            }
            OyunModuAciklama::EngelBaskaProfil(Profil::Dengeli | Profil::Performans) => {
                m.oyun_modu_engel_profil_degisti.to_owned()
            }
            OyunModuAciklama::EngelBaskasiTutuyor => m.oyun_modu_engel_baskasi_tutuyor.to_owned(),
            OyunModuAciklama::EngelPerformansYok => m.oyun_modu_engel_performans_yok.to_owned(),
            OyunModuAciklama::EngelProfilDegisti => m.oyun_modu_engel_profil_degisti.to_owned(),
            OyunModuAciklama::DisaridanBitti => m.oyun_modu_disaridan_bitti.to_owned(),
            OyunModuAciklama::Hata(DbusHatasi::ServisYok) => m.oyun_modu_hata_servis.to_owned(),
            OyunModuAciklama::Hata(DbusHatasi::IzinYok) => m.oyun_modu_hata_izin.to_owned(),
            OyunModuAciklama::Hata(DbusHatasi::Yok) => m.oyun_modu_hata_yok.to_owned(),
            OyunModuAciklama::Hata(DbusHatasi::Diger) => m.oyun_modu_hata_diger.to_owned(),
        }
    }
}

/// Arka plan iş parçacığından arayüze taşınan saf sonuç.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AcmaCevabi {
    Basladi,
    ZatenEtkin,
    UygunDegil(Engel),
    Hata(DbusHatasi),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OyunModuOlayi {
    IlkDurum(Result<ProfilDurumu, DbusHatasi>),
    AcmaSonucu { tutma_no: u64, sonuc: AcmaCevabi },
    KapatmaSonucu(Result<(), DbusHatasi>),
    DisaridanBitti { tutma_no: u64 },
}

/// Oyun modu kartının GTK'sız, saf durum makinesi.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OyunModuDurumu {
    pub gorunur: bool,
    pub anahtar_acik: bool,
    pub duyarli: bool,
    pub aciklama: OyunModuAciklama,
    son_tutma_no: u64,
    bekleyen_acma_no: Option<u64>,
    aktif_tutma_no: Option<u64>,
    /// `AcmaSonucu` kanala ulaşmadan önce gelen `DisaridanBitti` olayını hatırlar.
    erken_biten_no: Option<u64>,
}

impl OyunModuDurumu {
    pub fn yeni() -> Self {
        Self {
            gorunur: false,
            anahtar_acik: false,
            duyarli: false,
            aciklama: OyunModuAciklama::Hazir,
            son_tutma_no: 0,
            bekleyen_acma_no: None,
            aktif_tutma_no: None,
            erken_biten_no: None,
        }
    }

    /// Kullanıcı anahtarı açmak istediğinde yeni tutma sıra numarası üretir.
    pub fn acma_istegi_baslat(&mut self) -> Option<u64> {
        if !self.gorunur || !self.duyarli || self.anahtar_acik {
            return None;
        }
        self.son_tutma_no = self.son_tutma_no.wrapping_add(1);
        let no = self.son_tutma_no;
        self.bekleyen_acma_no = Some(no);
        self.erken_biten_no = None;
        self.duyarli = false;
        self.aciklama = OyunModuAciklama::Aciliyor;
        Some(no)
    }

    /// Kullanıcı anahtarı kapatmak istediğinde kapatma geçişini başlatır.
    pub fn kapatma_istegi_baslat(&mut self) -> bool {
        if !self.gorunur || !self.duyarli || !self.anahtar_acik {
            return false;
        }
        self.duyarli = false;
        self.aciklama = OyunModuAciklama::Kapatiliyor;
        true
    }

    /// Arka plan olayını işler; eski tutmalardan gelen geç bitişleri yok sayar.
    pub fn olay_uygula(&mut self, olay: OyunModuOlayi) {
        match olay {
            OyunModuOlayi::IlkDurum(Ok(_durum)) => {
                self.gorunur = true;
                self.anahtar_acik = false;
                self.duyarli = true;
                self.aciklama = OyunModuAciklama::Hazir;
            }
            OyunModuOlayi::IlkDurum(Err(_)) => {
                self.gorunur = false;
                self.anahtar_acik = false;
                self.duyarli = false;
            }
            OyunModuOlayi::AcmaSonucu { tutma_no, sonuc } => {
                if self.bekleyen_acma_no != Some(tutma_no) {
                    return;
                }
                self.bekleyen_acma_no = None;
                let erken_bitti = self.erken_biten_no.take() == Some(tutma_no);
                self.duyarli = true;
                self.anahtar_acik = false;
                self.aktif_tutma_no = None;
                match sonuc {
                    AcmaCevabi::Basladi if erken_bitti => {
                        self.aciklama = OyunModuAciklama::DisaridanBitti;
                    }
                    AcmaCevabi::Basladi => {
                        self.anahtar_acik = true;
                        self.aktif_tutma_no = Some(tutma_no);
                        self.aciklama = OyunModuAciklama::Acik;
                    }
                    AcmaCevabi::ZatenEtkin => self.aciklama = OyunModuAciklama::ZatenEtkin,
                    AcmaCevabi::UygunDegil(engel) => self.aciklama = engel_aciklamasi(engel),
                    AcmaCevabi::Hata(h) => self.aciklama = OyunModuAciklama::Hata(h),
                }
            }
            OyunModuOlayi::KapatmaSonucu(sonuc) => {
                self.duyarli = true;
                self.anahtar_acik = false;
                self.aktif_tutma_no = None;
                self.aciklama = match sonuc {
                    Ok(()) => OyunModuAciklama::Hazir,
                    Err(h) => OyunModuAciklama::Hata(h),
                };
            }
            OyunModuOlayi::DisaridanBitti { tutma_no } => {
                // `AcmaSonucu` henüz işlenmediyse bekleyen tutmanın erken bitişini hatırla.
                if self.bekleyen_acma_no == Some(tutma_no) {
                    self.erken_biten_no = Some(tutma_no);
                    return;
                }
                // Eski bir tutmadan geç gelen bitiş yeni tutmayı kapatmaz.
                if self.aktif_tutma_no != Some(tutma_no) {
                    return;
                }
                self.aktif_tutma_no = None;
                self.anahtar_acik = false;
                self.duyarli = true;
                self.aciklama = OyunModuAciklama::DisaridanBitti;
            }
        }
    }
}

fn engel_aciklamasi(engel: Engel) -> OyunModuAciklama {
    match engel {
        Engel::BaskaProfil(p) => OyunModuAciklama::EngelBaskaProfil(p),
        Engel::BaskasiTutuyor => OyunModuAciklama::EngelBaskasiTutuyor,
        Engel::PerformansYok => OyunModuAciklama::EngelPerformansYok,
        Engel::ProfilDegisti => OyunModuAciklama::EngelProfilDegisti,
    }
}

enum ArkaPlanKomutu {
    Ac { tutma_no: u64 },
    Kapat,
    Sonlandir,
}

struct ArkaPlanKolu {
    komut_tx: SyncSender<ArkaPlanKomutu>,
    durdur: Arc<AtomicBool>,
    bitti: Arc<(Mutex<bool>, Condvar)>,
}

impl ArkaPlanKolu {
    fn gonder(&self, komut: ArkaPlanKomutu) -> bool {
        self.komut_tx.try_send(komut).is_ok()
    }

    /// Kapanışta bırakma isteğini yollar ve iş parçacığının bitmesini en çok 1 sn bekler.
    fn kapat_ve_bekle(&self) {
        self.durdur.store(true, Ordering::Relaxed);
        let mut deneme = 0_u8;
        let mut komut = ArkaPlanKomutu::Sonlandir;
        loop {
            match self.komut_tx.try_send(komut) {
                Ok(()) | Err(TrySendError::Disconnected(_)) => break,
                Err(TrySendError::Full(geri)) => {
                    if deneme >= 20 {
                        return;
                    }
                    deneme += 1;
                    komut = geri;
                    thread::sleep(Duration::from_millis(10));
                }
            }
        }
        let kilit = self.bitti.0.lock().unwrap_or_else(|e| e.into_inner());
        let _ = self
            .bitti
            .1
            .wait_timeout_while(kilit, KAPANIS_BEKLEME, |tamam| !*tamam);
    }
}

/// Kanal doluyken olayı düşürmez; kapatma bayrağı kalkarsa bloklanmadan çıkar.
fn olay_gonder(
    tx: &SyncSender<OyunModuOlayi>,
    mut olay: OyunModuOlayi,
    durdur: &AtomicBool,
) -> bool {
    loop {
        match tx.try_send(olay) {
            Ok(()) => return true,
            Err(TrySendError::Disconnected(_)) => return false,
            Err(TrySendError::Full(geri)) => {
                if durdur.load(Ordering::Relaxed) {
                    return false;
                }
                olay = geri;
                thread::sleep(Duration::from_millis(10));
            }
        }
    }
}

fn isleyici_baslat<A: GucProfiliArkaUcu>(
    mut arka_uc: A,
    uygulama_kimligi: &'static str,
) -> Result<(ArkaPlanKolu, Receiver<OyunModuOlayi>), String> {
    let (komut_tx, komut_rx) = mpsc::sync_channel::<ArkaPlanKomutu>(8);
    let (olay_tx, olay_rx) = mpsc::sync_channel::<OyunModuOlayi>(16);
    let durdur = Arc::new(AtomicBool::new(false));
    let durdur_k = durdur.clone();
    let bitti = Arc::new((Mutex::new(false), Condvar::new()));
    let bitti_k = bitti.clone();

    thread::Builder::new()
        .name("oyun-modu".to_owned())
        .spawn(move || {
            let ilk = arka_uc.durum_oku();
            let _ = olay_gonder(&olay_tx, OyunModuOlayi::IlkDurum(ilk), &durdur_k);

            let mut aktif_tutma: Option<A::Tutma> = None;

            while let Ok(komut) = komut_rx.recv() {
                match komut {
                    ArkaPlanKomutu::Ac { tutma_no } => {
                        if let Some(eski) = aktif_tutma.take() {
                            let _ = arka_uc.birak(eski);
                        }
                        let olay_k = olay_tx.clone();
                        let dur_bitince = durdur_k.clone();
                        let bitince = Box::new(move || {
                            let _ = olay_gonder(
                                &olay_k,
                                OyunModuOlayi::DisaridanBitti { tutma_no },
                                &dur_bitince,
                            );
                        });
                        let cevap = match arka_uc.baslat(uygulama_kimligi, OYUN_MODU_NEDEN, bitince)
                        {
                            Ok(ArkaUcTutmaSonucu::Basladi(t)) => {
                                aktif_tutma = Some(t);
                                AcmaCevabi::Basladi
                            }
                            Ok(ArkaUcTutmaSonucu::ZatenEtkin) => AcmaCevabi::ZatenEtkin,
                            Ok(ArkaUcTutmaSonucu::UygunDegil(e)) => AcmaCevabi::UygunDegil(e),
                            Err(h) => AcmaCevabi::Hata(h),
                        };
                        let _ = olay_gonder(
                            &olay_tx,
                            OyunModuOlayi::AcmaSonucu {
                                tutma_no,
                                sonuc: cevap,
                            },
                            &durdur_k,
                        );
                    }
                    ArkaPlanKomutu::Kapat => {
                        let sonuc = match aktif_tutma.take() {
                            Some(t) => arka_uc.birak(t),
                            None => Ok(()),
                        };
                        let _ = olay_gonder(&olay_tx, OyunModuOlayi::KapatmaSonucu(sonuc), &durdur_k);
                    }
                    ArkaPlanKomutu::Sonlandir => {
                        if let Some(t) = aktif_tutma.take() {
                            let _ = arka_uc.birak(t);
                        }
                        break;
                    }
                }
            }

            if let Some(t) = aktif_tutma.take() {
                let _ = arka_uc.birak(t);
            }
            let mut tamam = bitti_k.0.lock().unwrap_or_else(|e| e.into_inner());
            *tamam = true;
            bitti_k.1.notify_all();
        })
        .map_err(|e| e.to_string())?;

    Ok((
        ArkaPlanKolu {
            komut_tx,
            durdur,
            bitti,
        },
        olay_rx,
    ))
}

struct KartIci {
    dil: Dil,
    durum: OyunModuDurumu,
    kol: Option<ArkaPlanKolu>,
    olay_rx: Option<Receiver<OyunModuOlayi>>,
    anahtar_kilitli: Cell<bool>,
    kok: gtk::Box,
    aciklama_etiket: gtk::Label,
    anahtar: gtk::Switch,
}

impl KartIci {
    fn gorunumu_yansit(&self) {
        let m = metin(self.dil);
        self.kok.set_visible(self.durum.gorunur);
        self.aciklama_etiket.set_text(&self.durum.aciklama.cumle(m));
        self.anahtar.set_sensitive(self.durum.duyarli);

        self.anahtar_kilitli.set(true);
        self.anahtar.set_active(self.durum.anahtar_acik);
        self.anahtar.set_state(self.durum.anahtar_acik);
        self.anahtar_kilitli.set(false);
    }
}

/// Özet sayfasındaki tek satırlık "Oyun modu" kartı.
pub struct OyunModuKarti {
    pub kok: gtk::Box,
    ic: Rc<RefCell<KartIci>>,
}

impl OyunModuKarti {
    pub fn yeni(dil: Dil, demo: DemoKipi) -> Self {
        let m = metin(dil);
        let kok = kart_kutusu(None);
        kok.set_visible(false);

        let satir = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        let metin_kutu = gtk::Box::new(gtk::Orientation::Vertical, 4);
        metin_kutu.set_hexpand(true);

        let baslik = gtk::Label::new(None);
        baslik.set_text(m.oyun_modu_baslik);
        baslik.set_xalign(0.0);
        baslik.add_css_class("kenar-baslik");

        let aciklama_etiket = gtk::Label::new(None);
        aciklama_etiket.set_text(m.oyun_modu_hazir);
        aciklama_etiket.set_xalign(0.0);
        aciklama_etiket.set_wrap(true);
        aciklama_etiket.add_css_class("soluk-yazi");

        metin_kutu.append(&baslik);
        metin_kutu.append(&aciklama_etiket);

        let anahtar = gtk::Switch::new();
        anahtar.set_valign(gtk::Align::Center);
        anahtar.set_sensitive(false);

        satir.append(&metin_kutu);
        satir.append(&anahtar);
        kok.append(&satir);

        let baslatilan = if demo.etkin() {
            isleyici_baslat(
                DemoGucProfili {
                    sorun: matches!(demo, DemoKipi::Sorun),
                },
                crate::UYGULAMA_KIMLIGI,
            )
            .ok()
        } else {
            isleyici_baslat(GercekGucProfili, crate::UYGULAMA_KIMLIGI).ok()
        };
        let (kol, olay_rx) = match baslatilan {
            Some((k, rx)) => (Some(k), Some(rx)),
            None => (None, None),
        };

        let ic = Rc::new(RefCell::new(KartIci {
            dil,
            durum: OyunModuDurumu::yeni(),
            kol,
            olay_rx,
            anahtar_kilitli: Cell::new(false),
            kok: kok.clone(),
            aciklama_etiket,
            anahtar: anahtar.clone(),
        }));

        {
            let ic_k = ic.clone();
            anahtar.connect_state_set(move |_sw, istenen| {
                let Ok(mut d) = ic_k.try_borrow_mut() else {
                    return glib::Propagation::Stop;
                };
                if d.anahtar_kilitli.get() {
                    return glib::Propagation::Proceed;
                }
                if istenen {
                    if let Some(tutma_no) = d.durum.acma_istegi_baslat() {
                        d.gorunumu_yansit();
                        let gonderildi = d
                            .kol
                            .as_ref()
                            .is_some_and(|k| k.gonder(ArkaPlanKomutu::Ac { tutma_no }));
                        if !gonderildi {
                            d.durum.olay_uygula(OyunModuOlayi::AcmaSonucu {
                                tutma_no,
                                sonuc: AcmaCevabi::Hata(DbusHatasi::Diger),
                            });
                            d.gorunumu_yansit();
                        }
                    }
                } else if d.durum.kapatma_istegi_baslat() {
                    d.gorunumu_yansit();
                    let gonderildi = d
                        .kol
                        .as_ref()
                        .is_some_and(|k| k.gonder(ArkaPlanKomutu::Kapat));
                    if !gonderildi {
                        d.durum
                            .olay_uygula(OyunModuOlayi::KapatmaSonucu(Err(DbusHatasi::Diger)));
                        d.gorunumu_yansit();
                    }
                }
                // Switch durumu yalnız gerçek arka plan yanıtı gelince güncellenir.
                glib::Propagation::Stop
            });
        }

        Self { kok, ic }
    }

    pub fn periyodik_isle(&self) {
        let Ok(mut d) = self.ic.try_borrow_mut() else {
            return;
        };
        let mut gelenler = Vec::new();
        if let Some(ref rx) = d.olay_rx {
            while let Ok(olay) = rx.try_recv() {
                gelenler.push(olay);
            }
        }
        if gelenler.is_empty() {
            return;
        }
        for olay in gelenler {
            d.durum.olay_uygula(olay);
        }
        d.gorunumu_yansit();
    }

    pub fn kapat(&self) {
        let kol = self.ic.try_borrow_mut().ok().and_then(|mut d| d.kol.take());
        if let Some(k) = kol {
            k.kapat_ve_bekle();
        }
    }
}

#[cfg(test)]
mod testler {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    fn dengeli_durum() -> ProfilDurumu {
        ProfilDurumu {
            etkin: Profil::Dengeli,
            profiller: vec![Profil::Dengeli, Profil::Performans],
            kisitlama: None,
            tutmalar: Vec::new(),
        }
    }

    struct SahteArkaUc {
        ilk_durum: Result<ProfilDurumu, DbusHatasi>,
        acma_sonucu: Box<
            dyn FnMut(Box<dyn FnOnce() + Send>) -> Result<ArkaUcTutmaSonucu<u32>, DbusHatasi>
                + Send,
        >,
        birakilan: Arc<AtomicUsize>,
    }

    impl GucProfiliArkaUcu for SahteArkaUc {
        type Tutma = u32;
        fn durum_oku(&mut self) -> Result<ProfilDurumu, DbusHatasi> {
            self.ilk_durum.clone()
        }
        fn baslat(
            &mut self,
            _uygulama_kimligi: &str,
            _neden: &str,
            bitince: Box<dyn FnOnce() + Send>,
        ) -> Result<ArkaUcTutmaSonucu<Self::Tutma>, DbusHatasi> {
            (self.acma_sonucu)(bitince)
        }
        fn birak(&mut self, _tutma: Self::Tutma) -> Result<(), DbusHatasi> {
            self.birakilan.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    }

    #[test]
    fn tum_sonuc_engel_ve_hatalar_iki_dilde_duz_cumle_uretir() {
        let (tr, en) = (metin(Dil::Tr), metin(Dil::En));
        let durumlar = [
            OyunModuAciklama::Hazir,
            OyunModuAciklama::Aciliyor,
            OyunModuAciklama::Kapatiliyor,
            OyunModuAciklama::Acik,
            OyunModuAciklama::ZatenEtkin,
            OyunModuAciklama::EngelBaskaProfil(Profil::Tasarruf),
            OyunModuAciklama::EngelBaskaProfil(Profil::Diger("eco".to_owned())),
            OyunModuAciklama::EngelBaskasiTutuyor,
            OyunModuAciklama::EngelPerformansYok,
            OyunModuAciklama::EngelProfilDegisti,
            OyunModuAciklama::DisaridanBitti,
            OyunModuAciklama::Hata(DbusHatasi::ServisYok),
            OyunModuAciklama::Hata(DbusHatasi::IzinYok),
            OyunModuAciklama::Hata(DbusHatasi::Yok),
            OyunModuAciklama::Hata(DbusHatasi::Diger),
        ];
        for d in durumlar {
            let (tr_s, en_s) = (d.cumle(tr), d.cumle(en));
            assert!(!tr_s.trim().is_empty() && !en_s.trim().is_empty());
            assert!(!tr_s.to_lowercase().contains("fps") && !en_s.to_lowercase().contains("fps"));
        }
        assert!(OyunModuAciklama::EngelBaskaProfil(Profil::Diger("eco".to_owned()))
            .cumle(tr)
            .contains("eco"));
    }

    #[test]
    fn durum_makinesi_gecisleri_ve_eski_bitisin_yok_sayilmasi() {
        let mut d = OyunModuDurumu::yeni();
        assert!(!d.gorunur && d.acma_istegi_baslat().is_none());

        d.olay_uygula(OyunModuOlayi::IlkDurum(Err(DbusHatasi::ServisYok)));
        assert!(!d.gorunur);

        d.olay_uygula(OyunModuOlayi::IlkDurum(Ok(dengeli_durum())));
        assert!(d.gorunur && !d.anahtar_acik && d.duyarli);

        let no1 = d.acma_istegi_baslat().unwrap();
        assert!(!d.duyarli && d.aciklama == OyunModuAciklama::Aciliyor);
        d.olay_uygula(OyunModuOlayi::AcmaSonucu { tutma_no: no1, sonuc: AcmaCevabi::Basladi });
        assert!(d.anahtar_acik && d.duyarli && d.aciklama == OyunModuAciklama::Acik);

        assert!(d.kapatma_istegi_baslat());
        d.olay_uygula(OyunModuOlayi::KapatmaSonucu(Ok(())));
        assert!(!d.anahtar_acik && d.duyarli);

        let no2 = d.acma_istegi_baslat().unwrap();
        d.olay_uygula(OyunModuOlayi::AcmaSonucu { tutma_no: no2, sonuc: AcmaCevabi::Basladi });
        assert!(d.anahtar_acik);

        // Birinci tutmadan geç gelen bitiş ikinci tutmayı kapatmaz
        d.olay_uygula(OyunModuOlayi::DisaridanBitti { tutma_no: no1 });
        assert!(d.anahtar_acik && d.aciklama == OyunModuAciklama::Acik);

        // İkinci tutmanın kendi bitişi kapatır
        d.olay_uygula(OyunModuOlayi::DisaridanBitti { tutma_no: no2 });
        assert!(!d.anahtar_acik && d.duyarli && d.aciklama == OyunModuAciklama::DisaridanBitti);
    }

    #[test]
    fn sahte_arka_uc_ile_disaridan_bitis_ve_kapanista_birakma() {
        let birakilan = Arc::new(AtomicUsize::new(0));
        let (bitir_tx, bitir_rx) = mpsc::channel::<Box<dyn FnOnce() + Send>>();
        let arka_uc = SahteArkaUc {
            ilk_durum: Ok(dengeli_durum()),
            acma_sonucu: Box::new(move |bitince| {
                let _ = bitir_tx.send(bitince);
                Ok(ArkaUcTutmaSonucu::Basladi(42))
            }),
            birakilan: birakilan.clone(),
        };
        let (kol, rx) = isleyici_baslat(arka_uc, "io.test.App").unwrap();
        assert!(matches!(rx.recv_timeout(Duration::from_secs(2)).unwrap(), OyunModuOlayi::IlkDurum(Ok(_))));

        assert!(kol.gonder(ArkaPlanKomutu::Ac { tutma_no: 1 }));
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            OyunModuOlayi::AcmaSonucu { tutma_no: 1, sonuc: AcmaCevabi::Basladi }
        );

        let bitince = bitir_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        thread::spawn(bitince).join().unwrap();
        assert_eq!(rx.recv_timeout(Duration::from_secs(2)).unwrap(), OyunModuOlayi::DisaridanBitti { tutma_no: 1 });

        kol.kapat_ve_bekle();
        assert_eq!(birakilan.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn demo_ve_demo_sorun_beklenen_sonucu_verir() {
        let mut normal = DemoGucProfili { sorun: false };
        assert!(matches!(normal.baslat("x", "y", Box::new(|| ())).unwrap(), ArkaUcTutmaSonucu::Basladi(())));
        let mut sorunlu = DemoGucProfili { sorun: true };
        assert!(matches!(
            sorunlu.baslat("x", "y", Box::new(|| ())).unwrap(),
            ArkaUcTutmaSonucu::UygunDegil(Engel::BaskaProfil(Profil::Tasarruf))
        ));
    }

    #[test]
    fn erken_disaridan_bitis_acma_sonucundan_once_gelirse_anahtar_kapali_kalir() {
        let mut d = OyunModuDurumu::yeni();
        d.olay_uygula(OyunModuOlayi::IlkDurum(Ok(dengeli_durum())));

        let no = d.acma_istegi_baslat().unwrap();
        // Yarış: bitince geri çağrısı AcmaSonucu'ndan önce kanala girip işleniyor.
        d.olay_uygula(OyunModuOlayi::DisaridanBitti { tutma_no: no });
        assert!(!d.anahtar_acik && !d.duyarli);

        d.olay_uygula(OyunModuOlayi::AcmaSonucu { tutma_no: no, sonuc: AcmaCevabi::Basladi });
        assert!(!d.anahtar_acik && d.duyarli && d.aciklama == OyunModuAciklama::DisaridanBitti);

        // Sonraki açma isteği önceki erken bitişten etkilenmez.
        let no2 = d.acma_istegi_baslat().unwrap();
        d.olay_uygula(OyunModuOlayi::AcmaSonucu { tutma_no: no2, sonuc: AcmaCevabi::Basladi });
        assert!(d.anahtar_acik && d.duyarli && d.aciklama == OyunModuAciklama::Acik);

        // Sahte arka uçta bitince `baslat` dönmeden önce çalışsa bile sonuç kapalı kalır.
        let birakilan = Arc::new(AtomicUsize::new(0));
        let arka_uc = SahteArkaUc {
            ilk_durum: Ok(dengeli_durum()),
            acma_sonucu: Box::new(|bitince| {
                bitince();
                Ok(ArkaUcTutmaSonucu::Basladi(7))
            }),
            birakilan,
        };
        let (kol, rx) = isleyici_baslat(arka_uc, "io.test.App").unwrap();
        let mut d2 = OyunModuDurumu::yeni();
        d2.olay_uygula(rx.recv_timeout(Duration::from_secs(2)).unwrap());
        let no_yaris = d2.acma_istegi_baslat().unwrap();
        assert!(kol.gonder(ArkaPlanKomutu::Ac { tutma_no: no_yaris }));
        let o1 = rx.recv_timeout(Duration::from_secs(2)).unwrap();
        let o2 = rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(matches!(o1, OyunModuOlayi::DisaridanBitti { tutma_no } if tutma_no == no_yaris));
        assert!(matches!(o2, OyunModuOlayi::AcmaSonucu { tutma_no, sonuc: AcmaCevabi::Basladi } if tutma_no == no_yaris));
        d2.olay_uygula(o1);
        d2.olay_uygula(o2);
        assert!(!d2.anahtar_acik && d2.duyarli && d2.aciklama == OyunModuAciklama::DisaridanBitti);
        kol.kapat_ve_bekle();
    }

    #[test]
    fn kanal_doluyken_bitis_olayi_kaybolmaz_ve_durdurmada_cikar() {
        let (tx, rx) = mpsc::sync_channel::<OyunModuOlayi>(1);
        let durdur = Arc::new(AtomicBool::new(false));
        assert!(olay_gonder(&tx, OyunModuOlayi::KapatmaSonucu(Ok(())), &durdur));

        let (tx_k, dur_k) = (tx.clone(), durdur.clone());
        let kol = thread::spawn(move || {
            olay_gonder(&tx_k, OyunModuOlayi::DisaridanBitti { tutma_no: 7 }, &dur_k)
        });
        thread::sleep(Duration::from_millis(25));
        assert_eq!(rx.recv_timeout(Duration::from_secs(1)).unwrap(), OyunModuOlayi::KapatmaSonucu(Ok(())));
        assert!(kol.join().unwrap());
        assert_eq!(rx.recv_timeout(Duration::from_secs(1)).unwrap(), OyunModuOlayi::DisaridanBitti { tutma_no: 7 });

        assert!(olay_gonder(&tx, OyunModuOlayi::KapatmaSonucu(Ok(())), &durdur));
        durdur.store(true, Ordering::Relaxed);
        assert!(!olay_gonder(&tx, OyunModuOlayi::DisaridanBitti { tutma_no: 8 }, &durdur));
    }
}
