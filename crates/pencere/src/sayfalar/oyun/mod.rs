//! Oyun sayfası (`kimlik "oyun"`, `SayfaGrubu::Ozel`):
//! Canlı FPS / kare süresi grafikleri, %1 ve %0,1 low, oyun bitince kara kutu
//! eşleştirmeli rapor, MangoHud yönergesi ve oyun kayıtlarını temizleme.

mod arka_plan;
mod bolumler;

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use adw::prelude::*;
use gtk::pango;

use ortak::ayar::Ayar;
use ortak::metin::{doldur, metin, Dil};
use oyun::istatistik::Yontem;
use oyun::izleyici::Durum as IzleyiciDurumu;
use oyun::yonerge::Baslatma;

use crate::grafik::{zaman_grafik_ciz, ZamanGrafikAyar, ZamanSerisi};
use crate::oyun_durum::{
    durum_rozeti, fps_bicimle, CanliGrafikVeri, CanliOyunOzeti, DemoOyunUretici, KayitOzeti,
    KAYIT_GECIKME_SN, MANGOHUD_KURULUM_KOMUTU,
};
use crate::renk::RenkPaleti;
use crate::robotik_durum::ms_bicimle;
use crate::sayfalar::oyun::arka_plan::{baslat as arka_plan_baslat, OyunArkaPlanKolu, OyunKomutu, OyunOlayi};
use crate::sayfalar::oyun::bolumler::{
    silme_onayi_goster, NasilKullanilirKarti, RaporKarti, SilKarti,
};
use crate::sayfalar::{
    flow_oge_gorunurlugu, kart_kutusu, sayfa_sarici, CizimBaglami, KenarGorsel, KenarOzet,
    MetrikBlok, Sayfa, SayfaGrubu,
};
use crate::veri::DemoKipi;

const DEMO_ARALIK: Duration = Duration::from_secs(1);

struct SayfaIci {
    dil: Dil,
    demo: DemoKipi,
    gorunur: bool,
    siliniyor: bool,
    kayit_ozeti: KayitOzeti,
    kol: Option<OyunArkaPlanKolu>,
    olay_rx: Option<Receiver<OyunOlayi>>,
    demo_uretici: Option<DemoOyunUretici>,
    son_demo_an: Option<Instant>,
    bekleyen_kenar_ozet: Option<KenarOzet>,
    son_oyun_adi: Option<String>,
    // Üst durum ve sonuç kartı
    oyun_ad_etiket: gtk::Label,
    durum_rozet: gtk::Label,
    anlik_fps_etiket: gtk::Label,
    ort_fps_blok: MetrikBlok,
    low1_blok: MetrikBlok,
    low01_blok: MetrikBlok,
    takilma_blok: MetrikBlok,
    yaklasik_not: gtk::Label,
    // Canlı grafikler
    grafikler_kart: gtk::Box,
    grafik_veri: Rc<RefCell<CanliGrafikVeri>>,
    fps_parca: Rc<RefCell<Vec<Vec<crate::kara_kutu::ZamanNoktasi>>>>,
    kare_parca: Rc<RefCell<Vec<Vec<crate::kara_kutu::ZamanNoktasi>>>>,
    fps_grafik: gtk::DrawingArea,
    kare_grafik: gtk::DrawingArea,
    // Alt kartlar
    rapor_karti: RaporKarti,
    nasil_karti: NasilKullanilirKarti,
    sil_karti: SilKarti,
    pencere: adw::ApplicationWindow,
    bildir: Rc<dyn Fn(&str)>,
}

pub struct OyunSayfasi {
    kok: gtk::ScrolledWindow,
    ic: Rc<RefCell<SayfaIci>>,
    dil: Dil,
}

impl OyunSayfasi {
    pub fn yeni(
        pencere: &adw::ApplicationWindow,
        baglam: CizimBaglami,
        ayar: &Ayar,
        demo: DemoKipi,
        bildir: Rc<dyn Fn(&str)>,
    ) -> Self {
        let dil = baglam.dil;
        let m = metin(dil);
        let demo_etkin = demo.etkin();
        let icerik = gtk::Box::new(gtk::Orientation::Vertical, 16);

        let gec_ic: Rc<RefCell<Option<Rc<RefCell<SayfaIci>>>>> = Rc::new(RefCell::new(None));

        // 1. Durum / sonuç kartı
        let durum_kart = kart_kutusu(None);

        let ust = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        let oyun_ad_etiket = gtk::Label::new(None);
        oyun_ad_etiket.set_text(m.sayfa_oyun);
        oyun_ad_etiket.set_xalign(0.0);
        oyun_ad_etiket.set_hexpand(true);
        oyun_ad_etiket.set_ellipsize(pango::EllipsizeMode::End);
        oyun_ad_etiket.add_css_class("bolum-baslik");

        let durum_rozet = gtk::Label::new(None);
        let (ilk_rozet, ilk_sinif) = durum_rozeti(IzleyiciDurumu::KayitYok, m);
        durum_rozet.set_text(ilk_rozet);
        durum_rozet.set_halign(gtk::Align::Start);
        durum_rozet.set_valign(gtk::Align::Center);
        durum_rozet.add_css_class("durum-rozet");
        rozet_sinifi_ayarla(&durum_rozet, ilk_sinif);

        ust.append(&oyun_ad_etiket);
        ust.append(&durum_rozet);
        durum_kart.append(&ust);

        let metrik_akis = gtk::FlowBox::new();
        metrik_akis.set_selection_mode(gtk::SelectionMode::None);
        metrik_akis.set_homogeneous(false);
        metrik_akis.set_column_spacing(20);
        metrik_akis.set_row_spacing(8);
        metrik_akis.set_min_children_per_line(1);
        metrik_akis.set_max_children_per_line(5);

        let anlik_kutu = gtk::Box::new(gtk::Orientation::Vertical, 2);
        let anlik_baslik = gtk::Label::new(None);
        anlik_baslik.set_text(m.oyun_anlik_fps);
        anlik_baslik.set_xalign(0.0);
        anlik_baslik.add_css_class("soluk-yazi");

        let anlik_fps_etiket = gtk::Label::new(None);
        anlik_fps_etiket.set_text("—");
        anlik_fps_etiket.set_xalign(0.0);
        anlik_fps_etiket.add_css_class("buyuk-yuzde");
        anlik_kutu.append(&anlik_baslik);
        anlik_kutu.append(&anlik_fps_etiket);

        let ort_fps_blok = MetrikBlok::yeni(m.oyun_ort_fps);
        let low1_blok = MetrikBlok::yeni(m.oyun_yuzde1_low);
        let low01_blok = MetrikBlok::yeni(m.oyun_binde1_low);
        let takilma_blok = MetrikBlok::yeni(m.oyun_takilma_sayisi);

        metrik_akis.insert(&anlik_kutu, -1);
        metrik_akis.insert(&ort_fps_blok.kutu, -1);
        metrik_akis.insert(&low1_blok.kutu, -1);
        metrik_akis.insert(&low01_blok.kutu, -1);
        metrik_akis.insert(&takilma_blok.kutu, -1);
        durum_kart.append(&metrik_akis);

        let yaklasik_not = gtk::Label::new(None);
        yaklasik_not.set_text(m.oyun_yaklasik_not);
        yaklasik_not.set_xalign(0.0);
        yaklasik_not.set_wrap(true);
        yaklasik_not.add_css_class("soluk-yazi");
        yaklasik_not.set_visible(false);
        durum_kart.append(&yaklasik_not);

        let low1_aciklama = gtk::Label::new(None);
        low1_aciklama.set_text(m.oyun_yuzde1_aciklama);
        low1_aciklama.set_xalign(0.0);
        low1_aciklama.set_wrap(true);
        low1_aciklama.add_css_class("soluk-yazi");
        durum_kart.append(&low1_aciklama);

        icerik.append(&durum_kart);

        // 2. Canlı FPS ve kare süresi grafikleri
        let grafik_veri = Rc::new(RefCell::new(CanliGrafikVeri::default()));
        let fps_parca = Rc::new(RefCell::new(Vec::<Vec<crate::kara_kutu::ZamanNoktasi>>::new()));
        let kare_parca = Rc::new(RefCell::new(Vec::<Vec<crate::kara_kutu::ZamanNoktasi>>::new()));
        let grafikler_kart = kart_kutusu(None);
        grafikler_kart.set_visible(false);

        let fps_baslik = gtk::Label::new(None);
        fps_baslik.set_text(m.oyun_grafik_fps);
        fps_baslik.set_xalign(0.0);
        fps_baslik.add_css_class("kart-baslik");
        grafikler_kart.append(&fps_baslik);

        let fps_grafik = gtk::DrawingArea::new();
        fps_grafik.set_content_height(135);
        fps_grafik.set_hexpand(true);
        {
            let b = baglam.clone();
            let gv = grafik_veri.clone();
            let fp = fps_parca.clone();
            fps_grafik.set_draw_func(move |_alan, cr, w, h| {
                let p = RenkPaleti::al(b.palet.get(), b.koyu.get());
                let (Ok(v), Ok(parca)) = (gv.try_borrow(), fp.try_borrow()) else {
                    return;
                };
                if parca.is_empty() {
                    return;
                }
                let tavan = v.fps_tavan.max(60.0);
                let ayar_c = ZamanGrafikAyar {
                    bas_ms: v.bas_ms,
                    son_ms: v.son_ms,
                    tavan: Some(tavan),
                    min_tavan: 60.0,
                    tavan_etiketi: Some(format!("{} FPS", fps_bicimle(tavan, b.dil))),
                    secilen_ms: None,
                };
                let seri = [ZamanSerisi {
                    parcalar: &parca,
                    renk: p.cpu,
                    tepe_goster: false,
                }];
                zaman_grafik_ciz(cr, w, h, &seri, &ayar_c, &p);
            });
        }
        grafikler_kart.append(&fps_grafik);

        let kare_baslik = gtk::Label::new(None);
        kare_baslik.set_text(m.oyun_grafik_kare_ms);
        kare_baslik.set_xalign(0.0);
        kare_baslik.add_css_class("kart-baslik");
        grafikler_kart.append(&kare_baslik);

        let kare_grafik = gtk::DrawingArea::new();
        kare_grafik.set_content_height(115);
        kare_grafik.set_hexpand(true);
        {
            let b = baglam;
            let gv = grafik_veri.clone();
            let kp = kare_parca.clone();
            kare_grafik.set_draw_func(move |_alan, cr, w, h| {
                let p = RenkPaleti::al(b.palet.get(), b.koyu.get());
                let (Ok(v), Ok(parca)) = (gv.try_borrow(), kp.try_borrow()) else {
                    return;
                };
                if parca.is_empty() {
                    return;
                }
                let tavan = v.kare_tavan_ms.max(33.3);
                let ayar_c = ZamanGrafikAyar {
                    bas_ms: v.bas_ms,
                    son_ms: v.son_ms,
                    tavan: Some(tavan),
                    min_tavan: 33.3,
                    tavan_etiketi: Some(ms_bicimle(tavan, b.dil)),
                    secilen_ms: None,
                };
                let seri = [ZamanSerisi {
                    parcalar: &parca,
                    renk: p.sicaklik,
                    tepe_goster: v.seyreltildi,
                }];
                zaman_grafik_ciz(cr, w, h, &seri, &ayar_c, &p);
            });
        }
        grafikler_kart.append(&kare_grafik);
        icerik.append(&grafikler_kart);

        // 3. Oyun raporu kartı
        let rapor_karti = RaporKarti::yeni(dil);
        icerik.append(&rapor_karti.kok);

        // 4. Nasıl kullanılır kartı
        let yeniden_bak: Rc<dyn Fn()> = {
            let g = gec_ic.clone();
            Rc::new(move || {
                let rc = g.try_borrow().ok().and_then(|o| o.clone());
                if let Some(rc) = rc {
                    if let Ok(ic) = rc.try_borrow() {
                        if let Some(ref kol) = ic.kol {
                            kol.gonder(OyunKomutu::YenidenBak);
                        }
                    }
                }
            })
        };
        let kurulum_kopyala: Rc<dyn Fn()> = {
            let p = pencere.clone();
            let b = bildir.clone();
            Rc::new(move || {
                p.clipboard().set_text(MANGOHUD_KURULUM_KOMUTU);
                b(m.oyun_komut_kopyalandi);
            })
        };
        let steam_kopyala: Rc<dyn Fn()> = {
            let g = gec_ic.clone();
            Rc::new(move || {
                let rc = g.try_borrow().ok().and_then(|o| o.clone());
                if let Some(rc) = rc {
                    if let Ok(ic) = rc.try_borrow() {
                        ic.komut_istegi(true);
                    }
                }
            })
        };
        let kabuk_kopyala: Rc<dyn Fn()> = {
            let g = gec_ic.clone();
            Rc::new(move || {
                let rc = g.try_borrow().ok().and_then(|o| o.clone());
                if let Some(rc) = rc {
                    if let Ok(ic) = rc.try_borrow() {
                        ic.komut_istegi(false);
                    }
                }
            })
        };
        let nasil_karti = NasilKullanilirKarti::yeni(
            dil,
            demo_etkin,
            yeniden_bak,
            kurulum_kopyala,
            steam_kopyala,
            kabuk_kopyala,
        );
        icerik.append(&nasil_karti.kok);

        // 5. Oyun kayıtlarını sil kartı
        let sil_tiklandi: Rc<dyn Fn()> = {
            let g = gec_ic.clone();
            Rc::new(move || {
                let rc = g.try_borrow().ok().and_then(|o| o.clone());
                if let Some(rc) = rc {
                    silme_onayi_ac(rc);
                }
            })
        };
        let sil_karti = SilKarti::yeni(dil, sil_tiklandi);
        icerik.append(&sil_karti.kok);

        let kok = sayfa_sarici(&icerik);

        let (kol, olay_rx, demo_uretici) = if demo_etkin {
            (
                None,
                None,
                Some(DemoOyunUretici::yeni(matches!(demo, DemoKipi::Sorun))),
            )
        } else {
            match arka_plan_baslat(ayar.clone(), m) {
                Ok((k, rx)) => (Some(k), Some(rx), None),
                Err(_) => (None, None, None),
            }
        };

        let ic = Rc::new(RefCell::new(SayfaIci {
            dil,
            demo,
            gorunur: false,
            siliniyor: false,
            kayit_ozeti: KayitOzeti::default(),
            kol,
            olay_rx,
            demo_uretici,
            son_demo_an: None,
            bekleyen_kenar_ozet: None,
            son_oyun_adi: None,
            oyun_ad_etiket,
            durum_rozet,
            anlik_fps_etiket,
            ort_fps_blok,
            low1_blok,
            low01_blok,
            takilma_blok,
            yaklasik_not,
            grafikler_kart,
            grafik_veri,
            fps_parca,
            kare_parca,
            fps_grafik,
            kare_grafik,
            rapor_karti,
            nasil_karti,
            sil_karti,
            pencere: pencere.clone(),
            bildir,
        }));
        if let Ok(mut g) = gec_ic.try_borrow_mut() {
            *g = Some(ic.clone());
        }

        if demo_etkin {
            if let Ok(mut d) = ic.try_borrow_mut() {
                d.demo_baslat();
            }
        }

        Self { kok, ic, dil }
    }
}

impl Sayfa for OyunSayfasi {
    fn kimlik(&self) -> &'static str {
        "oyun"
    }

    fn baslik(&self) -> &'static str {
        metin(self.dil).sayfa_oyun
    }

    fn grup(&self) -> SayfaGrubu {
        SayfaGrubu::Ozel
    }

    fn kok(&self) -> gtk::Widget {
        self.kok.clone().upcast()
    }

    fn kenar_gorseli(&self) -> KenarGorsel {
        KenarGorsel::Simge("input-gaming-symbolic")
    }

    fn baslangic_ozeti(&self) -> &'static str {
        metin(self.dil).oyun_kenar_kayit_yok
    }

    fn olcum_bagimli(&self) -> bool {
        false
    }

    fn goster(&mut self) {
        if let Ok(mut ic) = self.ic.try_borrow_mut() {
            ic.gorunur = true;
            if let Some(ref kol) = ic.kol {
                kol.gonder(OyunKomutu::Gorunur(true));
            }
        }
    }

    fn gizle(&mut self) {
        if let Ok(mut ic) = self.ic.try_borrow_mut() {
            ic.gorunur = false;
            if let Some(ref kol) = ic.kol {
                kol.gonder(OyunKomutu::Gorunur(false));
            }
        }
    }

    fn ciz(&self) {
        if let Ok(ic) = self.ic.try_borrow() {
            ic.fps_grafik.queue_draw();
            ic.kare_grafik.queue_draw();
        }
    }

    fn periyodik_isle(&mut self) -> Option<KenarOzet> {
        let mut ic = self.ic.try_borrow_mut().ok()?;
        if ic.demo.etkin() {
            if let Some(ozet) = ic.bekleyen_kenar_ozet.take() {
                return Some(ozet);
            }
            let zaman_geldi = ic.son_demo_an.is_none_or(|t| t.elapsed() >= DEMO_ARALIK);
            if ic.gorunur && zaman_geldi {
                return ic.demo_adim();
            }
            return None;
        }

        let mut olaylar = Vec::new();
        if let Some(ref rx) = ic.olay_rx {
            while let Ok(o) = rx.try_recv() {
                olaylar.push(o);
            }
        }
        let mut yeni_ozet = ic.bekleyen_kenar_ozet.take();
        for olay in olaylar {
            if let Some(oz) = ic.olay_isle(olay) {
                yeni_ozet = Some(oz);
            }
        }
        yeni_ozet
    }

    fn kapat(&mut self) {
        if let Ok(mut ic) = self.ic.try_borrow_mut() {
            ic.gorunur = false;
            if let Some(kol) = ic.kol.take() {
                kol.gonder(OyunKomutu::Kapat);
            }
        }
    }
}

impl SayfaIci {
    fn demo_baslat(&mut self) {
        let Some(ref mut uretici) = self.demo_uretici else {
            return;
        };
        let mh = uretici.mangohud();
        let kayit_ozeti = uretici.kayit_ozeti();
        let hazir_rapor = uretici.hazir_rapor();
        let canli = uretici.adim_uret();
        self.son_demo_an = Some(Instant::now());

        self.nasil_karti.mangohud_guncelle(mh);
        self.kayit_ozeti = kayit_ozeti;
        self.sil_karti.guncelle(kayit_ozeti, false);
        self.rapor_karti.guncelle(hazir_rapor.as_ref());
        let ozet = self.canli_yansit(canli);
        self.bekleyen_kenar_ozet = Some(ozet);
    }

    fn demo_adim(&mut self) -> Option<KenarOzet> {
        let canli = self.demo_uretici.as_mut()?.adim_uret();
        self.son_demo_an = Some(Instant::now());
        Some(self.canli_yansit(canli))
    }

    fn komut_istegi(&self, steam: bool) {
        let m = metin(self.dil);
        if self.demo.etkin() {
            if let Ok(b) = Baslatma::yeni(Path::new("/tmp/sysblackbox-demo-oyun"), KAYIT_GECIKME_SN) {
                let metin_k = if steam {
                    b.steam().unwrap_or_else(|| b.kabuk(&[]))
                } else {
                    b.kabuk(&[])
                };
                self.pencere.clipboard().set_text(&metin_k);
                (self.bildir)(m.oyun_komut_kopyalandi);
            }
            return;
        }
        if let Some(ref kol) = self.kol {
            kol.gonder(OyunKomutu::KomutHazirla { steam });
        }
    }

    fn olay_isle(&mut self, olay: OyunOlayi) -> Option<KenarOzet> {
        let m = metin(self.dil);
        match olay {
            OyunOlayi::MangoHudDurumu(mh) => {
                self.nasil_karti.mangohud_guncelle(mh);
                None
            }
            OyunOlayi::Canli(canli) => Some(self.canli_yansit(canli)),
            OyunOlayi::RaporHazir(rapor) => {
                if let Some(ref r) = rapor {
                    if let Some(ref ad) = r.rapor.oyun {
                        self.son_oyun_adi = Some(ad.clone());
                    }
                }
                self.rapor_karti.guncelle(rapor.as_ref());
                self.son_oyun_adi.as_ref().map(|ad| KenarOzet {
                    metin: doldur(m.oyun_kenar_son, &[("oyun", ad)]),
                    durum: None,
                })
            }
            OyunOlayi::KayitOzeti(ozet) => {
                self.kayit_ozeti = ozet;
                self.sil_karti.guncelle(ozet, self.siliniyor);
                None
            }
            OyunOlayi::KomutSonucu(Ok(komut)) => {
                self.nasil_karti.hata_goster(None);
                self.pencere.clipboard().set_text(&komut);
                (self.bildir)(m.oyun_komut_kopyalandi);
                None
            }
            OyunOlayi::KomutSonucu(Err(hata)) => {
                self.nasil_karti.hata_goster(Some(&hata));
                (self.bildir)(&hata);
                None
            }
            OyunOlayi::SilmeSonucu(sonuc) => {
                self.siliniyor = false;
                self.sil_karti.guncelle(self.kayit_ozeti, false);
                match sonuc {
                    Ok(_) => {
                        self.son_oyun_adi = None;
                        (self.bildir)(m.oyun_sil_basarili);
                        Some(KenarOzet {
                            metin: m.oyun_kenar_kayit_yok.to_owned(),
                            durum: None,
                        })
                    }
                    Err(hata) => {
                        (self.bildir)(&hata);
                        None
                    }
                }
            }
        }
    }

    fn canli_yansit(&mut self, canli: CanliOyunOzeti) -> KenarOzet {
        let dil = self.dil;
        let m = metin(dil);
        if let Some(ref ad) = canli.oyun_adi {
            self.son_oyun_adi = Some(ad.clone());
        }

        self.oyun_ad_etiket
            .set_text(canli.oyun_adi.as_deref().unwrap_or(m.sayfa_oyun));
        let (rozet_yazi, rozet_sinif) = durum_rozeti(canli.durum, m);
        self.durum_rozet.set_text(rozet_yazi);
        rozet_sinifi_ayarla(&self.durum_rozet, rozet_sinif);

        match canli.anlik_fps {
            Some(fps) => self
                .anlik_fps_etiket
                .set_text(&format!("{} FPS", fps_bicimle(fps, dil))),
            None => self.anlik_fps_etiket.set_text("—"),
        }

        if let Some(ref ist) = canli.istatistik {
            self.ort_fps_blok
                .deger
                .set_text(&format!("{} FPS", fps_bicimle(ist.ort_fps, dil)));
            match ist.dusuk_yuzde_1 {
                Some(v) => self
                    .low1_blok
                    .deger
                    .set_text(&format!("{} FPS", fps_bicimle(v, dil))),
                None => self
                    .low1_blok
                    .deger
                    .set_text(&format!("— ({})", m.oyun_daha_fazla_kare)),
            }
            match ist.dusuk_binde_1 {
                Some(v) => self
                    .low01_blok
                    .deger
                    .set_text(&format!("{} FPS", fps_bicimle(v, dil))),
                None => self
                    .low01_blok
                    .deger
                    .set_text(&format!("— ({})", m.oyun_daha_fazla_kare)),
            }
            self.takilma_blok
                .deger
                .set_text(&canli.takilma_sayisi.to_string());
            self.yaklasik_not
                .set_visible(ist.yontem == Yontem::Ornekleme);
            flow_oge_gorunurlugu(&self.ort_fps_blok.kutu, true);
            flow_oge_gorunurlugu(&self.low1_blok.kutu, true);
            flow_oge_gorunurlugu(&self.low01_blok.kutu, true);
            flow_oge_gorunurlugu(&self.takilma_blok.kutu, true);
        } else {
            self.ort_fps_blok.deger.set_text("—");
            self.low1_blok.deger.set_text("—");
            self.low01_blok.deger.set_text("—");
            self.takilma_blok.deger.set_text("—");
            self.yaklasik_not.set_visible(false);
        }

        let grafik_var = !canli.grafik.fps_noktalar.is_empty();
        self.grafikler_kart.set_visible(grafik_var);
        let mut g_veri = canli.grafik;
        let fps_n = std::mem::take(&mut g_veri.fps_noktalar);
        let kare_n = std::mem::take(&mut g_veri.kare_noktalar);
        if let Ok(mut fp) = self.fps_parca.try_borrow_mut() {
            fp.clear();
            if !fps_n.is_empty() {
                fp.push(fps_n);
            }
        }
        if let Ok(mut kp) = self.kare_parca.try_borrow_mut() {
            kp.clear();
            if !kare_n.is_empty() {
                kp.push(kare_n);
            }
        }
        if let Ok(mut gv) = self.grafik_veri.try_borrow_mut() {
            *gv = g_veri;
        }
        if grafik_var {
            self.fps_grafik.queue_draw();
            self.kare_grafik.queue_draw();
        }

        if matches!(canli.durum, IzleyiciDurumu::Yaziliyor) {
            if let Some(fps) = canli.anlik_fps {
                return KenarOzet {
                    metin: doldur(m.oyun_kenar_fps, &[("fps", &fps_bicimle(fps, dil))]),
                    durum: None,
                };
            }
        }
        if let Some(ref ad) = self.son_oyun_adi {
            KenarOzet {
                metin: doldur(m.oyun_kenar_son, &[("oyun", ad)]),
                durum: None,
            }
        } else {
            KenarOzet {
                metin: m.oyun_kenar_kayit_yok.to_owned(),
                durum: None,
            }
        }
    }

    fn silmeyi_baslat(&mut self) {
        let m = metin(self.dil);
        if self.demo.etkin() {
            if let Some(ref mut u) = self.demo_uretici {
                u.kayitlari_sil();
            }
            self.kayit_ozeti = KayitOzeti::default();
            self.sil_karti.guncelle(self.kayit_ozeti, false);
            self.rapor_karti.guncelle(None);
            (self.bildir)(m.oyun_sil_basarili);
            return;
        }
        if self.siliniyor {
            return;
        }
        self.siliniyor = true;
        self.sil_karti.guncelle(self.kayit_ozeti, true);
        if let Some(ref kol) = self.kol {
            kol.gonder(OyunKomutu::KayitlariSil);
        }
    }
}

fn silme_onayi_ac(ic: Rc<RefCell<SayfaIci>>) {
    let (pencere, adet, m) = {
        let Ok(d) = ic.try_borrow() else {
            return;
        };
        if d.siliniyor || d.kayit_ozeti.dosya_sayisi == 0 {
            return;
        }
        (d.pencere.clone(), d.kayit_ozeti.dosya_sayisi, metin(d.dil))
    };

    silme_onayi_goster(&pencere, adet, m, move || {
        if let Ok(mut d) = ic.try_borrow_mut() {
            d.silmeyi_baslat();
        }
    });
}

fn rozet_sinifi_ayarla(etiket: &gtk::Label, sinif: &str) {
    for eski in ["durum-normal", "durum-uyari", "durum-kritik", "durum-bilgi"] {
        etiket.remove_css_class(eski);
    }
    etiket.add_css_class(sinif);
}
