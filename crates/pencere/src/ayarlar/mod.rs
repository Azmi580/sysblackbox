//! Ayarlar penceresi yöneticisi, tek açık pencere kurulumu ve arka plan koordinasyonu.
//!
//! Bellek sızıntısını önlemek için pencere bileşenlerine bağlanan hiçbir kapanış
//! pencereye, `AyarKontrolleri`'ne veya üst düğümlere güçlü başvuru tutmaz
//! (`downgrade()` / `Rc::downgrade`).

mod gorunum_bolum;
mod mantik;
mod sistem_bolum;
mod yazici;

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;

use adw::prelude::*;
use gtk::{gdk, glib};

use ortak::ayar::{kullanici_ayar_yolu, Ayar};
use ortak::kayit::{kayit_klasoru, sil as kayitlari_sil};
use ortak::metin::{doldur, metin, Dil, Metin};

use crate::ajan_yonet;
use crate::ayar_yaz::{Deger, Hata, Sonuc};
use crate::ayarlar::gorunum_bolum::{gorunum_grubu_kur, BaslangicKontrolu};
use crate::ayarlar::mantik::{
    ajan_yeniden_baslatma_gerekli_mi, gpu_secimi_anahtardan, SayiSinirlari, YenidenBaslatTakibi,
};
use crate::ayarlar::sistem_bolum::{
    AnlikYazFn, AyarKontrolleri, GecikmeliIptalFn, GecikmeliYazFn, KontrolKurBaglami,
};
use crate::ayarlar::yazici::{AyarYazici, YaziciYanit};
use crate::gorunum::GorunumModeli;
use crate::sayfalar::gecmis::silme_onayi_goster;

pub use crate::ayarlar::mantik::ayar_hata_metni;

const SAYI_GECIKME_MS: u64 = 500;

/// Ayarlar penceresi açılırken ana pencereden aktarılan bağlam.
pub struct AyarlarBaglami {
    pub ana_pencere: adw::ApplicationWindow,
    pub dil: Dil,
    pub gorunum_modeli: Rc<GorunumModeli>,
    pub gpu_sayisi: usize,
    pub mini_ac: Rc<dyn Fn()>,
    pub ayar_degisti: Rc<dyn Fn()>,
    pub ana_bildir: Rc<dyn Fn(&str)>,
}

struct AcikPencere {
    pencere: adw::Window,
    toast_katmani: adw::ToastOverlay,
    bozuk_serit: gtk::Box,
    bozuk_mesaj: gtk::Label,
    bozuk_yol: gtk::Label,
    kontroller: Rc<AyarKontrolleri>,
    baslangic: Rc<BaslangicKontrolu>,
    yeniden_baslat_revealer: gtk::Revealer,
    yeniden_baslat_dugme: gtk::Button,
    yeniden_baslat_spinner: gtk::Spinner,
    bekleyenleri_bosalt: Rc<dyn Fn()>,
    kaynaklari_temizle: Rc<dyn Fn()>,
    dosya_bozuk: Cell<bool>,
    m: &'static Metin,
    ayar_degisti: Rc<dyn Fn()>,
}

impl AcikPencere {
    fn toast_goster(&self, ileti: &str) {
        let guvenli = glib::markup_escape_text(ileti);
        let bildirim = adw::Toast::new(&guvenli);
        bildirim.set_timeout(4);
        self.toast_katmani.add_toast(bildirim);
    }

    fn bozuk_durum_goster(&self, hata: Option<&Hata>, yol: Option<&Path>) {
        match hata {
            Some(h) => {
                self.dosya_bozuk.set(true);
                let gosterilen_yol = yol.unwrap_or_else(|| Path::new("ayar.yaml"));
                let ileti = ayar_hata_metni(h, "ust_bar", "gpu_goster", gosterilen_yol, self.m);
                self.bozuk_mesaj.set_text(&ileti);
                self.bozuk_yol.set_text(&doldur(
                    self.m.ayarlar_bozuk_yol,
                    &[("yol", &gosterilen_yol.display().to_string())],
                ));
                self.bozuk_serit.set_visible(true);
                self.kontroller.dosya_etkin_ayarla(false);
            }
            None => {
                self.dosya_bozuk.set(false);
                self.bozuk_serit.set_visible(false);
                self.kontroller.dosya_etkin_ayarla(true);
            }
        }
    }

    fn yeniden_baslat_durumunu_yansit(&self, takip: &YenidenBaslatTakibi) {
        let suruyor = takip.suruyor_mu();
        self.yeniden_baslat_revealer
            .set_reveal_child(takip.serit_gosterilmeli_mi());
        self.yeniden_baslat_dugme.set_sensitive(!suruyor);
        if suruyor {
            self.yeniden_baslat_spinner.set_visible(true);
            self.yeniden_baslat_spinner.start();
        } else {
            self.yeniden_baslat_spinner.stop();
            self.yeniden_baslat_spinner.set_visible(false);
        }
    }
}

/// Tek bir Ayarlar penceresinin yaşam döngüsünü, yazıcı iş parçacığını, yeniden başlatma
/// ve kayıt silme durumlarını ana pencere ömrü boyunca yönetir.
pub struct AyarlarYoneticisi {
    demo: bool,
    ayar_yolu: Option<PathBuf>,
    yazici: Rc<RefCell<AyarYazici>>,
    son_istek: Rc<RefCell<BTreeMap<(&'static str, &'static str), u64>>>,
    son_ajan_istek_no: Rc<Cell<u64>>,
    sinirlar: Rc<RefCell<Option<SayiSinirlari>>>,
    yeniden_baslat_takibi: Rc<RefCell<YenidenBaslatTakibi>>,
    yeniden_baslat_rx: Rc<RefCell<Option<Receiver<(u64, Result<(), String>)>>>>,
    silme_suruyor: Rc<Cell<bool>>,
    silme_rx: Rc<RefCell<Option<Receiver<Result<usize, String>>>>>,
    demo_ayar: Rc<RefCell<Ayar>>,
    demo_otomatik: Rc<Cell<bool>>,
    son_ayar_degisti: Rc<RefCell<Option<Rc<dyn Fn()>>>>,
    son_ana_bildir: Rc<RefCell<Option<Rc<dyn Fn(&str)>>>>,
    son_m: Rc<Cell<Option<&'static Metin>>>,
    acik: Rc<RefCell<Option<AcikPencere>>>,
}

impl AyarlarYoneticisi {
    pub fn yeni(demo: bool) -> Self {
        let ayar_yolu = if demo { None } else { kullanici_ayar_yolu() };
        let yazici = AyarYazici::baslat(ayar_yolu.clone());
        Self {
            demo,
            ayar_yolu,
            yazici: Rc::new(RefCell::new(yazici)),
            son_istek: Rc::new(RefCell::new(BTreeMap::new())),
            son_ajan_istek_no: Rc::new(Cell::new(0)),
            sinirlar: Rc::new(RefCell::new(None)),
            yeniden_baslat_takibi: Rc::new(RefCell::new(YenidenBaslatTakibi::yeni())),
            yeniden_baslat_rx: Rc::new(RefCell::new(None)),
            silme_suruyor: Rc::new(Cell::new(false)),
            silme_rx: Rc::new(RefCell::new(None)),
            demo_ayar: Rc::new(RefCell::new(Ayar::metinden(""))),
            demo_otomatik: Rc::new(Cell::new(true)),
            son_ayar_degisti: Rc::new(RefCell::new(None)),
            son_ana_bildir: Rc::new(RefCell::new(None)),
            son_m: Rc::new(Cell::new(None)),
            acik: Rc::new(RefCell::new(None)),
        }
    }

    /// Pencere açıksa öne getirir; değilse yeni non-modal Ayarlar penceresi kurar.
    pub fn ac_veya_one_getir(&self, baglam: AyarlarBaglami) {
        let m = metin(baglam.dil);
        *self.son_ayar_degisti.borrow_mut() = Some(baglam.ayar_degisti.clone());
        *self.son_ana_bildir.borrow_mut() = Some(baglam.ana_bildir.clone());
        self.son_m.set(Some(m));

        if let Ok(mevcut) = self.acik.try_borrow() {
            if let Some(ref p) = *mevcut {
                p.kontroller.gpu_gorunurluk_ayarla(baglam.gpu_sayisi);
                p.pencere.present();
                return;
            }
        }

        let acik = self.pencere_kur(baglam, m);
        let pencere = acik.pencere.clone();
        if let Ok(mut slot) = self.acik.try_borrow_mut() {
            *slot = Some(acik);
        }
        pencere.present();
    }

    /// Ana pencereden yeni ölçüm gelince GPU eşik ve kart seçimi satırlarının görünürlüğünü günceller.
    pub fn gpu_durumunu_guncelle(&self, gpu_sayisi: usize) {
        if let Ok(mevcut) = self.acik.try_borrow() {
            if let Some(ref p) = *mevcut {
                p.kontroller.gpu_gorunurluk_ayarla(gpu_sayisi);
            }
        }
    }

    /// Ana döngü zamanlayıcısından (~100 ms) çağrılır; yazıcı, silme, başlangıç ve yeniden başlatma
    /// yanıtlarını arayüze taşır (Ayarlar penceresi kapalıyken de sonuçlar ana pencereye bildirilir).
    pub fn arka_plan_isle(&self) {
        let mut yazici_yanitlari = Vec::new();
        if let Ok(y) = self.yazici.try_borrow() {
            while let Some(yanit) = y.try_recv() {
                yazici_yanitlari.push(yanit);
            }
        }

        for yanit in yazici_yanitlari {
            self.yazici_yanitini_isle(yanit);
        }

        self.silme_yanitini_isle();
        self.yeniden_baslat_yanitini_isle();

        if let Ok(mevcut) = self.acik.try_borrow() {
            if let Some(ref p) = *mevcut {
                if let Some(hata) = p.baslangic.yanit_isle() {
                    p.toast_goster(&hata);
                }
            }
        }
    }

    /// Ana pencere kapanırken elle yazılmış son sayıları işleyip bekleyen tüm yazmaları
    /// bitirir, açık Ayarlar penceresini kapatır ve yazıcı iş parçacığını temizce sonlandırır.
    pub fn kapat_ve_bekle(&self) {
        let kapatilacak = self.acik.try_borrow_mut().ok().and_then(|mut s| s.take());
        if let Some(p) = kapatilacak {
            p.kontroller.spinleri_guncelle();
            (p.bekleyenleri_bosalt)();
            (p.kaynaklari_temizle)();
            p.pencere.destroy();
        }
        if let Ok(mut y) = self.yazici.try_borrow_mut() {
            y.kapat_ve_bekle();
        }
    }

    fn bildir_pencere_veya_ana(&self, ileti: &str) {
        if let Ok(mevcut) = self.acik.try_borrow() {
            if let Some(ref p) = *mevcut {
                p.toast_goster(ileti);
                return;
            }
        }
        if let Some(ref bildir) = *self.son_ana_bildir.borrow() {
            bildir(ileti);
        }
    }

    fn yazici_yanitini_isle(&self, yanit: YaziciYanit) {
        match yanit {
            YaziciYanit::Sinirlar(s) => {
                *self.sinirlar.borrow_mut() = Some(s);
                if let Ok(mevcut) = self.acik.try_borrow() {
                    if let Some(ref p) = *mevcut {
                        let guncel = if self.demo {
                            self.demo_ayar.borrow().clone()
                        } else {
                            Ayar::yukle()
                        };
                        p.kontroller
                            .sinirlari_uygula(&s, &guncel, !p.dosya_bozuk.get());
                    }
                }
            }
            YaziciYanit::DosyaDurumu { ayar, bozuk } => {
                if let Ok(mevcut) = self.acik.try_borrow() {
                    if let Some(ref p) = *mevcut {
                        p.bozuk_durum_goster(bozuk.as_ref(), self.ayar_yolu.as_deref());
                        p.kontroller.ayar_uygula(&ayar);
                        if let Some(ref s) = *self.sinirlar.borrow() {
                            p.kontroller.sinirlari_uygula(s, &ayar, bozuk.is_none());
                        }
                    }
                }
            }
            YaziciYanit::Yazildi {
                istek_id,
                bolum,
                anahtar,
                sonuc,
                guncel_ayar,
            } => {
                let guncel_istek = self
                    .son_istek
                    .try_borrow()
                    .ok()
                    .and_then(|h| h.get(&(bolum, anahtar)).copied())
                    .is_none_or(|son| son == istek_id);

                match sonuc {
                    Ok(Sonuc::Yazildi) => {
                        if ajan_yeniden_baslatma_gerekli_mi(bolum, anahtar) {
                            let mut takip = self.yeniden_baslat_takibi.borrow_mut();
                            takip.ajan_ayari_yazildi(istek_id);
                            if let Ok(mevcut) = self.acik.try_borrow() {
                                if let Some(ref p) = *mevcut {
                                    p.yeniden_baslat_durumunu_yansit(&takip);
                                }
                            }
                        }
                        if let Ok(mevcut) = self.acik.try_borrow() {
                            if let Some(ref p) = *mevcut {
                                (p.ayar_degisti)();
                            } else if let Some(ref f) = *self.son_ayar_degisti.borrow() {
                                f();
                            }
                        }
                    }
                    Ok(Sonuc::Degismedi) => {}
                    Err(hata) => {
                        let yol = self
                            .ayar_yolu
                            .as_deref()
                            .unwrap_or_else(|| Path::new("ayar.yaml"));
                        if let Ok(mevcut) = self.acik.try_borrow() {
                            if let Some(ref p) = *mevcut {
                                let ileti = ayar_hata_metni(&hata, bolum, anahtar, yol, p.m);
                                p.toast_goster(&ileti);
                                // Yalnız başarısız olan anahtar geri alınır; başka anahtardaki
                                // bekleyen 500 ms değişikliklere dokunulmaz.
                                if guncel_istek {
                                    p.kontroller.anahtari_geri_al(bolum, anahtar, &guncel_ayar);
                                }
                                if matches!(
                                    hata,
                                    Hata::BozukYaml { .. }
                                        | Hata::KokEslemeDegil
                                        | Hata::SembolikBag
                                        | Hata::NormalDosyaDegil
                                        | Hata::SahipBaskasi
                                        | Hata::Utf8Degil
                                        | Hata::CokBuyuk
                                ) {
                                    p.bozuk_durum_goster(Some(&hata), self.ayar_yolu.as_deref());
                                }
                                return;
                            }
                        }
                        if let Some(m) = self.son_m.get() {
                            let ileti = ayar_hata_metni(&hata, bolum, anahtar, yol, m);
                            self.bildir_pencere_veya_ana(&ileti);
                        }
                    }
                }
            }
        }
    }

    fn silme_yanitini_isle(&self) {
        let gelen = {
            let Ok(mut slot) = self.silme_rx.try_borrow_mut() else {
                return;
            };
            let Some(rx) = slot.as_ref() else {
                return;
            };
            match rx.try_recv() {
                Ok(sonuc) => {
                    *slot = None;
                    Some(sonuc)
                }
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => {
                    *slot = None;
                    None
                }
            }
        };
        let Some(sonuc) = gelen else {
            return;
        };
        self.silme_suruyor.set(false);
        if let Ok(mevcut) = self.acik.try_borrow() {
            if let Some(ref p) = *mevcut {
                p.kontroller.sil_dugme_etkin(true);
            }
        }
        let Some(m) = self.son_m.get() else {
            return;
        };
        match sonuc {
            Ok(_) => self.bildir_pencere_veya_ana(m.gecmis_sil_basarili),
            Err(h) => self.bildir_pencere_veya_ana(&doldur(m.gecmis_sil_hata, &[("hata", &h)])),
        }
    }

    fn yeniden_baslat_yanitini_isle(&self) {
        let gelen = {
            let Ok(mut slot) = self.yeniden_baslat_rx.try_borrow_mut() else {
                return;
            };
            let Some(rx) = slot.as_ref() else {
                return;
            };
            match rx.try_recv() {
                Ok(sonuc) => {
                    *slot = None;
                    Some(sonuc)
                }
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => {
                    *slot = None;
                    None
                }
            }
        };
        let Some((kapsanan_no, sonuc)) = gelen else {
            return;
        };

        {
            let mut takip = self.yeniden_baslat_takibi.borrow_mut();
            takip.tamamlandi(kapsanan_no, sonuc.is_ok());
            if let Ok(mevcut) = self.acik.try_borrow() {
                if let Some(ref p) = *mevcut {
                    p.yeniden_baslat_durumunu_yansit(&takip);
                }
            }
        }

        match sonuc {
            Ok(()) => {
                if let Some(m) = self.son_m.get() {
                    self.bildir_pencere_veya_ana(m.ayarlar_yeniden_baslatildi);
                }
            }
            Err(mesaj) => self.bildir_pencere_veya_ana(&mesaj),
        }
    }

    fn pencere_kur(&self, baglam: AyarlarBaglami, m: &'static Metin) -> AcikPencere {
        let pencere = adw::Window::builder()
            .transient_for(&baglam.ana_pencere)
            .destroy_with_parent(true)
            .modal(false)
            .title(m.ayarlar_pencere_baslik)
            .default_width(640)
            .default_height(680)
            .width_request(360)
            .height_request(400)
            .build();

        let stil = adw::StyleManager::default();
        if stil.is_dark() {
            pencere.add_css_class("koyu");
        }
        let koyu_sinyal = {
            let p_zayif = pencere.downgrade();
            stil.connect_dark_notify(move |sm| {
                if let Some(p) = p_zayif.upgrade() {
                    if sm.is_dark() {
                        p.add_css_class("koyu");
                    } else {
                        p.remove_css_class("koyu");
                    }
                }
            })
        };

        let toast_katmani = adw::ToastOverlay::new();
        let ana_kutu = gtk::Box::new(gtk::Orientation::Vertical, 0);

        let ust_bar = adw::HeaderBar::new();
        let baslik = adw::WindowTitle::new(m.ayarlar_pencere_baslik, "");
        ust_bar.set_title_widget(Some(&baslik));
        ana_kutu.append(&ust_bar);

        // Demo kipi bilgi şeridi
        if self.demo {
            let demo_serit = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            demo_serit.add_css_class("bilgi-seridi");
            let demo_etiket = gtk::Label::new(None);
            demo_etiket.set_text(m.ayarlar_demo_not);
            demo_etiket.set_xalign(0.0);
            demo_etiket.set_wrap(true);
            demo_etiket.set_hexpand(true);
            demo_serit.append(&demo_etiket);
            ana_kutu.append(&demo_serit);
        }

        // Bozuk ayar.yaml uyarı şeridi
        let bozuk_serit = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        bozuk_serit.add_css_class("bilgi-seridi");
        bozuk_serit.set_visible(false);

        let bozuk_metin_kutu = gtk::Box::new(gtk::Orientation::Vertical, 2);
        bozuk_metin_kutu.set_hexpand(true);
        let bozuk_baslik = gtk::Label::new(None);
        bozuk_baslik.set_text(m.ayarlar_bozuk_baslik);
        bozuk_baslik.set_xalign(0.0);
        bozuk_baslik.add_css_class("kart-baslik");
        let bozuk_mesaj = gtk::Label::new(None);
        bozuk_mesaj.set_xalign(0.0);
        bozuk_mesaj.set_wrap(true);
        let bozuk_yol = gtk::Label::new(None);
        bozuk_yol.set_xalign(0.0);
        bozuk_yol.set_wrap(true);
        bozuk_yol.add_css_class("soluk-yazi");
        bozuk_metin_kutu.append(&bozuk_baslik);
        bozuk_metin_kutu.append(&bozuk_mesaj);
        bozuk_metin_kutu.append(&bozuk_yol);

        let yeniden_dene = gtk::Button::with_label(m.ayarlar_yeniden_dene);
        yeniden_dene.set_valign(gtk::Align::Center);
        {
            let yazici_k = self.yazici.clone();
            yeniden_dene.connect_clicked(move |_| {
                if let Ok(y) = yazici_k.try_borrow() {
                    y.dosyayi_denetle();
                }
            });
        }
        bozuk_serit.append(&bozuk_metin_kutu);
        bozuk_serit.append(&yeniden_dene);
        ana_kutu.append(&bozuk_serit);

        // Kaydırılabilir içerik + adw::Clamp (600)
        let gruplar_kutu = gtk::Box::new(gtk::Orientation::Vertical, 20);
        gruplar_kutu.set_margin_top(16);
        gruplar_kutu.set_margin_bottom(20);
        gruplar_kutu.set_margin_start(16);
        gruplar_kutu.set_margin_end(16);

        // Yeniden başlat şeridi (kaydırma dışında, pencerenin altında)
        let (baslangic_serit, baslangic_suruyor) = {
            let t = self.yeniden_baslat_takibi.borrow();
            (t.serit_gosterilmeli_mi(), t.suruyor_mu())
        };
        let yeniden_baslat_revealer = gtk::Revealer::builder()
            .transition_type(gtk::RevealerTransitionType::SlideUp)
            .reveal_child(baslangic_serit)
            .build();
        let yeniden_baslat_kutu = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        yeniden_baslat_kutu.add_css_class("bilgi-seridi");
        let yeniden_baslat_etiket = gtk::Label::new(None);
        yeniden_baslat_etiket.set_text(m.ayarlar_yeniden_baslat_metin);
        yeniden_baslat_etiket.set_xalign(0.0);
        yeniden_baslat_etiket.set_wrap(true);
        yeniden_baslat_etiket.set_hexpand(true);

        let yeniden_baslat_spinner = gtk::Spinner::new();
        yeniden_baslat_spinner.set_visible(baslangic_suruyor);
        if baslangic_suruyor {
            yeniden_baslat_spinner.start();
        }

        let yeniden_baslat_dugme = gtk::Button::with_label(m.ayarlar_yeniden_baslat_dugme);
        yeniden_baslat_dugme.add_css_class("suggested-action");
        yeniden_baslat_dugme.set_valign(gtk::Align::Center);
        yeniden_baslat_dugme.set_sensitive(!baslangic_suruyor);

        yeniden_baslat_kutu.append(&yeniden_baslat_etiket);
        yeniden_baslat_kutu.append(&yeniden_baslat_spinner);
        yeniden_baslat_kutu.append(&yeniden_baslat_dugme);
        yeniden_baslat_revealer.set_child(Some(&yeniden_baslat_kutu));

        // 500 ms durulma tamponu ve anlık/gecikmeli yazıcı geri çağrıları (yalnız zayıf bileşen ref'i)
        type BekleyenHarita = BTreeMap<(&'static str, &'static str), Deger>;
        let bekleyen: Rc<RefCell<BekleyenHarita>> = Rc::new(RefCell::new(BTreeMap::new()));
        let zamanlayici: Rc<RefCell<Option<glib::SourceId>>> = Rc::new(RefCell::new(None));

        let yaz_gonder: AnlikYazFn = {
            let demo = self.demo;
            let demo_ayar = self.demo_ayar.clone();
            let yazici_k = self.yazici.clone();
            let son_istek_k = self.son_istek.clone();
            let son_ajan_no = self.son_ajan_istek_no.clone();
            let takip_k = self.yeniden_baslat_takibi.clone();
            let revealer_zayif = yeniden_baslat_revealer.downgrade();
            let ayar_yolu_var = self.ayar_yolu.is_some();
            let toast_zayif = toast_katmani.downgrade();
            Rc::new(move |bolum, anahtar, deger| {
                if demo {
                    if let Ok(mut a) = demo_ayar.try_borrow_mut() {
                        demo_ayara_uygula(&mut a, bolum, anahtar, &deger);
                    }
                    if ajan_yeniden_baslatma_gerekli_mi(bolum, anahtar) {
                        let no = son_ajan_no.get().saturating_add(1);
                        son_ajan_no.set(no);
                        if let Ok(mut t) = takip_k.try_borrow_mut() {
                            t.ajan_ayari_yazildi(no);
                        }
                        if let Some(rev) = revealer_zayif.upgrade() {
                            rev.set_reveal_child(true);
                        }
                    }
                    return;
                }
                if !ayar_yolu_var {
                    if let Some(toast_k) = toast_zayif.upgrade() {
                        let guvenli = glib::markup_escape_text(m.ayarlar_yol_bulunamadi);
                        let bildirim = adw::Toast::new(&guvenli);
                        bildirim.set_timeout(4);
                        toast_k.add_toast(bildirim);
                    }
                    return;
                }
                if let Ok(y) = yazici_k.try_borrow() {
                    let id = y.yaz(bolum, anahtar, deger);
                    if ajan_yeniden_baslatma_gerekli_mi(bolum, anahtar) {
                        son_ajan_no.set(son_ajan_no.get().max(id));
                    }
                    if let Ok(mut h) = son_istek_k.try_borrow_mut() {
                        h.insert((bolum, anahtar), id);
                    }
                }
            })
        };

        let bekleyenleri_bosalt: Rc<dyn Fn()> = {
            let bekleyen_k = bekleyen.clone();
            let zam_k = zamanlayici.clone();
            let gonder_k = yaz_gonder.clone();
            Rc::new(move || {
                if let Ok(mut z) = zam_k.try_borrow_mut() {
                    if let Some(id) = z.take() {
                        id.remove();
                    }
                }
                let isler: Vec<_> = bekleyen_k
                    .try_borrow_mut()
                    .map(|mut h| std::mem::take(&mut *h).into_iter().collect())
                    .unwrap_or_default();
                for ((bolum, anahtar), deger) in isler {
                    gonder_k(bolum, anahtar, deger);
                }
            })
        };

        let gecikmeli_iptal: GecikmeliIptalFn = {
            let bekleyen_k = bekleyen.clone();
            Rc::new(move |bolum, anahtar| {
                if let Ok(mut h) = bekleyen_k.try_borrow_mut() {
                    h.remove(&(bolum, anahtar));
                }
            })
        };

        let gecikmeli_yaz: GecikmeliYazFn = {
            let bekleyen_k = bekleyen;
            let zam_k = zamanlayici;
            let gonder_k = yaz_gonder.clone();
            Rc::new(move |bolum, anahtar, deger| {
                if let Ok(mut h) = bekleyen_k.try_borrow_mut() {
                    h.insert((bolum, anahtar), deger);
                }
                if let Ok(mut z) = zam_k.try_borrow_mut() {
                    if let Some(eski) = z.take() {
                        eski.remove();
                    }
                    let bek_ic = bekleyen_k.clone();
                    let zam_ic = zam_k.clone();
                    let gon_ic = gonder_k.clone();
                    let yeni_id = glib::timeout_add_local_once(
                        Duration::from_millis(SAYI_GECIKME_MS),
                        move || {
                            if let Ok(mut slot) = zam_ic.try_borrow_mut() {
                                *slot = None;
                            }
                            let isler: Vec<_> = bek_ic
                                .try_borrow_mut()
                                .map(|mut h| std::mem::take(&mut *h).into_iter().collect())
                                .unwrap_or_default();
                            for ((b, a), d) in isler {
                                gon_ic(b, a, d);
                            }
                        },
                    );
                    *z = Some(yeni_id);
                }
            })
        };

        // Kaydı sil geri çağrısı: alıcı ve "sürüyor" durumu yöneticide, pencere/kontroller zayıf.
        let kontroller_zayif: Rc<RefCell<std::rc::Weak<AyarKontrolleri>>> =
            Rc::new(RefCell::new(std::rc::Weak::new()));
        let kaydi_sil: Rc<dyn Fn()> = {
            let p_zayif = pencere.downgrade();
            let demo = self.demo;
            let toast_zayif = toast_katmani.downgrade();
            let sil_suruyor = self.silme_suruyor.clone();
            let sil_rx_k = self.silme_rx.clone();
            let kont_zayif = kontroller_zayif.clone();
            Rc::new(move || {
                if sil_suruyor.get() {
                    return;
                }
                let Some(p) = p_zayif.upgrade() else {
                    return;
                };
                let toast_ic = toast_zayif.clone();
                let sil_sur_ic = sil_suruyor.clone();
                let sil_rx_ic = sil_rx_k.clone();
                let kont_ic = kont_zayif.clone();
                silme_onayi_goster(&p, m, move || {
                    if demo {
                        if let Some(toast_k) = toast_ic.upgrade() {
                            let guvenli = glib::markup_escape_text(m.gecmis_sil_demo_basarili);
                            let bildirim = adw::Toast::new(&guvenli);
                            bildirim.set_timeout(4);
                            toast_k.add_toast(bildirim);
                        }
                        return;
                    }
                    if sil_sur_ic.get() {
                        return;
                    }
                    sil_sur_ic.set(true);
                    if let Some(c) = kont_ic.try_borrow().ok().and_then(|w| w.upgrade()) {
                        c.sil_dugme_etkin(false);
                    }
                    let (tx, rx) = mpsc::sync_channel::<Result<usize, String>>(1);
                    if let Ok(mut slot) = sil_rx_ic.try_borrow_mut() {
                        *slot = Some(rx);
                    }
                    let _ = thread::Builder::new()
                        .name("ayar-kayit-sil".to_owned())
                        .spawn(move || {
                            let sonuc = match kayit_klasoru() {
                                Some(klasor) => kayitlari_sil(&klasor).map_err(|e| e.to_string()),
                                None => Err(m.gecmis_klasor_yok.to_owned()),
                            };
                            let _ = tx.try_send(sonuc);
                        });
                });
            })
        };

        // Bölümleri oluştur
        let (gorunum_grup, gorunum_dinleyici_id) =
            gorunum_grubu_kur(baglam.gorunum_modeli.clone(), m);
        let baslangic_ayar = if self.demo {
            self.demo_ayar.borrow().clone()
        } else {
            Ayar::yukle()
        };
        let ros_goster = self.demo || robotik::ros_var_mi();

        let kontroller = Rc::new(AyarKontrolleri::kur(KontrolKurBaglami {
            baslangic: &baslangic_ayar,
            gpu_sayisi: baglam.gpu_sayisi,
            demo: self.demo,
            ros_goster,
            silme_suruyor: self.silme_suruyor.get(),
            dil: baglam.dil,
            m,
            anlik_yaz: yaz_gonder,
            gecikmeli_yaz,
            gecikmeli_iptal,
            kaydi_sil,
            mini_ac: baglam.mini_ac,
        }));
        *kontroller_zayif.borrow_mut() = Rc::downgrade(&kontroller);

        let baslangic = Rc::new(BaslangicKontrolu::kur(
            self.demo,
            self.demo_otomatik.clone(),
            m,
        ));

        gruplar_kutu.append(&gorunum_grup);
        gruplar_kutu.append(&kontroller.ust_bar_grup);
        gruplar_kutu.append(&kontroller.kara_kutu_grup);
        gruplar_kutu.append(&kontroller.bildirim_grup);
        if let Some(ref ros_g) = kontroller.ros_grup {
            gruplar_kutu.append(ros_g);
        }
        gruplar_kutu.append(&baslangic.grup);
        gruplar_kutu.append(&kontroller.yuzen_grup);

        let clamp = adw::Clamp::builder()
            .maximum_size(600)
            .child(&gruplar_kutu)
            .build();
        let kaydirma = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .hexpand(true)
            .child(&clamp)
            .build();
        ana_kutu.append(&kaydirma);
        ana_kutu.append(&yeniden_baslat_revealer);

        toast_katmani.set_child(Some(&ana_kutu));
        pencere.set_content(Some(&toast_katmani));

        // Yeniden başlat düğmesi: alıcı ve sayaç yöneticide, bileşenler zayıf başvuru.
        {
            let demo = self.demo;
            let kont_zayif = Rc::downgrade(&kontroller);
            let bosalt_k = bekleyenleri_bosalt.clone();
            let yazici_k = self.yazici.clone();
            let son_ajan_no = self.son_ajan_istek_no.clone();
            let takip_k = self.yeniden_baslat_takibi.clone();
            let yb_rx_k = self.yeniden_baslat_rx.clone();
            let rev_zayif = yeniden_baslat_revealer.downgrade();
            let spin_zayif = yeniden_baslat_spinner.downgrade();
            let toast_zayif = toast_katmani.downgrade();
            yeniden_baslat_dugme.connect_clicked(move |dugme| {
                if let Some(k) = kont_zayif.upgrade() {
                    k.spinleri_guncelle();
                }
                bosalt_k();
                let kapsanan_no = son_ajan_no.get();
                if demo {
                    if let Ok(mut t) = takip_k.try_borrow_mut() {
                        if let Some(an) = t.baslat(kapsanan_no) {
                            t.tamamlandi(an, true);
                        }
                        if let Some(rev) = rev_zayif.upgrade() {
                            rev.set_reveal_child(t.serit_gosterilmeli_mi());
                        }
                    }
                    if let Some(toast_k) = toast_zayif.upgrade() {
                        let guvenli = glib::markup_escape_text(m.ayarlar_yeniden_baslat_demo);
                        let bildirim = adw::Toast::new(&guvenli);
                        bildirim.set_timeout(4);
                        toast_k.add_toast(bildirim);
                    }
                    return;
                }

                let baslatma_no = {
                    let Ok(mut t) = takip_k.try_borrow_mut() else {
                        return;
                    };
                    let Some(an) = t.baslat(kapsanan_no) else {
                        return;
                    };
                    an
                };

                dugme.set_sensitive(false);
                if let Some(sp) = spin_zayif.upgrade() {
                    sp.set_visible(true);
                    sp.start();
                }

                let bosalt_ack = yazici_k
                    .try_borrow()
                    .ok()
                    .and_then(|y| y.bosaltma_kanali_gonder());
                let (tx, rx) = mpsc::sync_channel::<(u64, Result<(), String>)>(1);
                if let Ok(mut slot) = yb_rx_k.try_borrow_mut() {
                    *slot = Some(rx);
                }

                let _ = thread::Builder::new()
                    .name("ajan-yeniden-baslat".to_owned())
                    .spawn(move || {
                        if let Some(ack) = bosalt_ack {
                            let _ = ack.recv();
                        }
                        let sonuc = ajan_yonet::yeniden_baslat()
                            .map(|_| ())
                            .map_err(|h| h.mesaj(m));
                        let _ = tx.try_send((baslatma_no, sonuc));
                    });
            });
        }

        // Esc ile kapatma (zayıf pencere başvurusu)
        let tus_denetleyici = gtk::EventControllerKey::new();
        {
            let p_zayif = pencere.downgrade();
            tus_denetleyici.connect_key_pressed(move |_, tus, _, _| {
                if tus == gdk::Key::Escape {
                    if let Some(p) = p_zayif.upgrade() {
                        p.close();
                    }
                    glib::Propagation::Stop
                } else {
                    glib::Propagation::Proceed
                }
            });
        }
        pencere.add_controller(tus_denetleyici);

        // Tek seferlik temizleme yardımcısı (close_request, destroy ve kapat_ve_bekle için)
        let kaynaklari_temizle: Rc<dyn Fn()> = {
            let model_k = baglam.gorunum_modeli;
            let dinleyici_slot = Cell::new(Some(gorunum_dinleyici_id));
            let koyu_slot = Cell::new(Some(koyu_sinyal));
            Rc::new(move || {
                if let Some(id) = dinleyici_slot.take() {
                    model_k.dinleyici_kaldir(id);
                }
                if let Some(id) = koyu_slot.take() {
                    adw::StyleManager::default().disconnect(id);
                }
            })
        };

        // Kapanışta elle yazılmış sayıları güncelle, bekleyenleri hemen gönder, slotu boşalt
        {
            let kont_zayif = Rc::downgrade(&kontroller);
            let bosalt_k = bekleyenleri_bosalt.clone();
            let temizle_k = kaynaklari_temizle.clone();
            let acik_k = self.acik.clone();
            pencere.connect_close_request(move |_| {
                if let Some(k) = kont_zayif.upgrade() {
                    k.spinleri_guncelle();
                }
                bosalt_k();
                temizle_k();
                if let Ok(mut slot) = acik_k.try_borrow_mut() {
                    *slot = None;
                }
                glib::Propagation::Proceed
            });
        }

        // destroy_with_parent ile kapanma durumunda da dinleyici ve slot kalmasın.
        {
            let temizle_k = kaynaklari_temizle.clone();
            let acik_k = self.acik.clone();
            pencere.connect_destroy(move |_| {
                temizle_k();
                if let Ok(mut slot) = acik_k.try_borrow_mut() {
                    *slot = None;
                }
            });
        }

        // Önbellekte sınır varsa hemen uygula; yoksa arka planda hesapla.
        if let Some(ref s) = *self.sinirlar.borrow() {
            kontroller.sinirlari_uygula(s, &baslangic_ayar, true);
        } else if let Ok(y) = self.yazici.try_borrow() {
            y.sinirlari_iste();
        }
        if !self.demo {
            if let Ok(y) = self.yazici.try_borrow() {
                y.dosyayi_denetle();
            }
        }

        AcikPencere {
            pencere,
            toast_katmani,
            bozuk_serit,
            bozuk_mesaj,
            bozuk_yol,
            kontroller,
            baslangic,
            yeniden_baslat_revealer,
            yeniden_baslat_dugme,
            yeniden_baslat_spinner,
            bekleyenleri_bosalt,
            kaynaklari_temizle,
            dosya_bozuk: Cell::new(false),
            m,
            ayar_degisti: baglam.ayar_degisti,
        }
    }
}

fn demo_ayara_uygula(ayar: &mut Ayar, bolum: &str, anahtar: &str, deger: &Deger) {
    match (bolum, anahtar, deger) {
        ("ust_bar", "gpu_goster", Deger::Mantik(b)) => ayar.gpu_goster = *b,
        ("ust_bar", "gpu_secimi", Deger::Metin(s)) => {
            if let Some(secim) = gpu_secimi_anahtardan(s) {
                ayar.gpu_secimi = secim;
            }
        }
        ("esikler", "cpu_sicaklik_uyari_c", Deger::Sayi(n)) => ayar.cpu_sicaklik_uyari_c = *n,
        ("esikler", "cpu_sicaklik_kritik_c", Deger::Sayi(n)) => ayar.cpu_sicaklik_kritik_c = *n,
        ("esikler", "gpu_sicaklik_uyari_c", Deger::Sayi(n)) => ayar.gpu_sicaklik_uyari_c = *n,
        ("esikler", "gpu_sicaklik_kritik_c", Deger::Sayi(n)) => ayar.gpu_sicaklik_kritik_c = *n,
        ("kara_kutu", "acik", Deger::Mantik(b)) => ayar.kara_kutu.acik = *b,
        ("kara_kutu", "ayrinti_saat", Deger::Sayi(n)) => ayar.kara_kutu.ayrinti_saat = *n,
        ("kara_kutu", "ozet_gun", Deger::Sayi(n)) => ayar.kara_kutu.ozet_gun = *n,
        ("kara_kutu", "en_cok_mb", Deger::Sayi(n)) => ayar.kara_kutu.en_cok_mb = *n,
        ("kara_kutu", "ros_kaydi", Deger::Mantik(b)) => ayar.kara_kutu.ros_kaydi = *b,
        ("kara_kutu", "ros_topicleri", Deger::Liste(l)) => ayar.kara_kutu.ros_topicleri = l.clone(),
        ("kara_kutu", "ros_domain_id", Deger::Sayi(n)) => {
            ayar.kara_kutu.ros_domain_id = u32::try_from(*n).ok();
        }
        ("kara_kutu", "ros_domain_id", Deger::VarsayilanaDon) => {
            ayar.kara_kutu.ros_domain_id = None;
        }
        ("bildirim", "acik", Deger::Mantik(b)) => ayar.bildirim.acik = *b,
        ("yuzen_gosterge", "grafik_sn", Deger::Sayi(n)) => ayar.yuzen_gosterge.grafik_sn = *n,
        ("yuzen_gosterge", "yoklama_ms", Deger::Sayi(n)) => ayar.yuzen_gosterge.yoklama_ms = *n,
        ("yuzen_gosterge", "fps_yenileme_ms", Deger::Sayi(n)) => {
            ayar.yuzen_gosterge.fps_yenileme_ms = *n;
        }
        _ => {}
    }
}
