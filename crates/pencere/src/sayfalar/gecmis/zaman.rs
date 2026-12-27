//! Geçmiş sayfasının "Zaman çizgisi" kipi görünümü:
//! 1 saat / 24 saat / 30 gün seçimi, özet kartı, ortak zaman eksenli grafikler ve seçilen an.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;

use ortak::ayar::Ayar;
use ortak::metin::{doldur, metin, Dil};

use crate::bicim::{sicaklik, sure, yuzde_tam};
use crate::kara_kutu::{
    en_yakin_kayit, klavye_hedef_ms, Aralik, GecmisDurumu, KlavyeKomutu, SecimSonucu, YuklenenVeri,
};
use crate::sayfalar::gecmis::bicimle::{bagli_secim_cubugu, kapali_not_kutusu, sonuc_karti_kur};
use crate::sayfalar::gecmis::grafikler::{GecmisGrafikler, GrafikVerisi};
use crate::sayfalar::gecmis::secilen_an::SecilenAnKarti;
use crate::sayfalar::{flow_oge_gorunurlugu, CizimBaglami, MetrikBlok};

pub struct ZamanGorunumu {
    pub kok: gtk::Box,
    dil: Dil,
    kapali_not_kutu: gtk::Box,
    durum_sayfa: adw::StatusPage,
    veri_kutu: gtk::Box,
    sure_blok: MetrikBlok,
    cpu_blok: MetrikBlok,
    bellek_blok: MetrikBlok,
    sicaklik_blok: MetrikBlok,
    en_yogun_dugme: gtk::Button,
    en_yogun_zaman_ms: Cell<Option<u64>>,
    grafik_veri: Rc<RefCell<GrafikVerisi>>,
    grafikler: GecmisGrafikler,
    secilen_an: SecilenAnKarti,
}

impl ZamanGorunumu {
    pub fn yeni(
        baglam: &CizimBaglami,
        ayar: &Ayar,
        git: Rc<dyn Fn(&str)>,
        aralik_degisti: Rc<dyn Fn(Aralik)>,
        secim_degisti: Rc<dyn Fn(Option<u64>)>,
        klavye_adim: Rc<dyn Fn(KlavyeKomutu, i32)>,
        en_yogun_tiklandi: Rc<dyn Fn()>,
    ) -> Self {
        let dil = baglam.dil;
        let m = metin(dil);
        let kok = gtk::Box::new(gtk::Orientation::Vertical, 16);

        let (aralik_kutu, aralik_dugmeleri) = bagli_secim_cubugu(
            &[
                (Aralik::Saat1, m.gecmis_aralik_1s),
                (Aralik::Saat24, m.gecmis_aralik_24s),
                (Aralik::Gun30, m.gecmis_aralik_30g),
            ],
            Aralik::Saat24,
        );
        kok.append(&aralik_kutu);

        let kapali_not_kutu = kapali_not_kutusu(m);
        kok.append(&kapali_not_kutu);

        let durum_sayfa = adw::StatusPage::builder()
            .icon_name("document-open-recent-symbolic")
            .title(m.gecmis_yukleniyor)
            .vexpand(true)
            .build();
        kok.append(&durum_sayfa);

        let veri_kutu = gtk::Box::new(gtk::Orientation::Vertical, 16);
        veri_kutu.set_visible(false);

        let (sonuc_kart, sure_blok, cpu_blok, bellek_blok, sicaklik_blok, en_yogun_dugme) =
            sonuc_karti_kur(m);
        veri_kutu.append(&sonuc_kart);

        let grafik_veri = Rc::new(RefCell::new(GrafikVerisi::yeni(ayar.kara_kutu.clone())));
        let grafikler =
            GecmisGrafikler::yeni(baglam, grafik_veri.clone(), secim_degisti, klavye_adim);
        veri_kutu.append(&grafikler.kok);

        let secilen_an = SecilenAnKarti::yeni(dil, git);
        veri_kutu.append(&secilen_an.kok);
        kok.append(&veri_kutu);

        for (aralik, dugme) in aralik_dugmeleri {
            let cb = aralik_degisti.clone();
            dugme.connect_toggled(move |d| {
                if d.is_active() {
                    cb(aralik);
                }
            });
        }

        en_yogun_dugme.connect_clicked(move |_| {
            en_yogun_tiklandi();
        });

        Self {
            kok,
            dil,
            kapali_not_kutu,
            durum_sayfa,
            veri_kutu,
            sure_blok,
            cpu_blok,
            bellek_blok,
            sicaklik_blok,
            en_yogun_dugme,
            en_yogun_zaman_ms: Cell::new(None),
            grafik_veri,
            grafikler,
            secilen_an,
        }
    }

    pub fn en_yogun_zaman_ms(&self) -> Option<u64> {
        self.en_yogun_zaman_ms.get()
    }

    pub fn ciz(&self) {
        self.grafikler.ciz();
    }

    pub fn bellegi_bosalt(&self) {
        if let Ok(mut gv) = self.grafik_veri.try_borrow_mut() {
            gv.kayitlar.clear();
            gv.kayitlar.shrink_to_fit();
            gv.birlesik = None;
            gv.gpu_anahtarlari.clear();
            gv.ros_var = false;
            gv.ros_olaylari.clear();
            gv.veri_surumu = gv.veri_surumu.wrapping_add(1);
        }
        self.grafikler.onbellegi_temizle();
    }

    pub fn secimi_sifirla(&self) {
        if let Ok(mut gv) = self.grafik_veri.try_borrow_mut() {
            gv.secilen_ms = None;
            gv.secim_sonucu = None;
        }
        self.secilen_an.gizle();
    }

    pub fn yukleniyor_goster(&self) {
        let m = metin(self.dil);
        self.kapali_not_kutu.set_visible(false);
        self.veri_kutu.set_visible(false);
        self.durum_sayfa.set_title(m.gecmis_yukleniyor);
        self.durum_sayfa.set_description(None);
        self.durum_sayfa.set_visible(true);
    }

    pub fn durum_ekrani_goster(&self, baslik: &str, aciklama: Option<&str>, kapali_not: bool) {
        self.bellegi_bosalt();
        self.kapali_not_kutu.set_visible(kapali_not);
        self.veri_kutu.set_visible(false);
        self.durum_sayfa.set_title(baslik);
        self.durum_sayfa.set_description(aciklama);
        self.durum_sayfa.set_visible(true);
    }

    /// Durumu arayüze yansıtır ve "Kaydı sil" kartının görünür olup olmayacağını döner.
    pub fn durumu_yansit(
        &self,
        aralik: Aralik,
        simdi_ms: u64,
        durum: GecmisDurumu,
        ayar: &Ayar,
    ) -> bool {
        let m = metin(self.dil);
        match durum {
            GecmisDurumu::Veri(yuklenen) => {
                self.kapali_not_kutu.set_visible(yuklenen.kayit_kapali_notu);
                self.durum_sayfa.set_visible(false);
                self.veri_kutu.set_visible(true);
                self.veriyi_uygula(aralik, simdi_ms, yuklenen, ayar);
                true
            }
            GecmisDurumu::HicKayitYok => {
                self.durum_ekrani_goster(
                    m.gecmis_kayit_yok_baslik,
                    Some(m.gecmis_kayit_yok_aciklama),
                    false,
                );
                false
            }
            GecmisDurumu::KayitKapaliBos => {
                self.durum_ekrani_goster(
                    m.gecmis_kapali_baslik,
                    Some(m.gecmis_kapali_aciklama),
                    false,
                );
                false
            }
            GecmisDurumu::DosyalarBozuk => {
                self.durum_ekrani_goster(
                    m.gecmis_bozuk_baslik,
                    Some(m.gecmis_bozuk_aciklama),
                    false,
                );
                true
            }
            GecmisDurumu::AralikBos { kayit_kapali_notu } => {
                self.durum_ekrani_goster(
                    m.gecmis_aralik_bos_baslik,
                    Some(m.gecmis_aralik_bos_aciklama),
                    kayit_kapali_notu,
                );
                true
            }
        }
    }

    fn veriyi_uygula(&self, aralik: Aralik, simdi_ms: u64, yuklenen: YuklenenVeri, ayar: &Ayar) {
        let dil = self.dil;
        let m = metin(dil);
        let bas_ms = simdi_ms.saturating_sub(aralik.sure_ms());
        let ozet = yuklenen.ozet;

        self.sure_blok
            .deger
            .set_text(&sure(ozet.kaydedilen_ms / 1000, dil));

        match ozet.cpu {
            Some(c) => {
                let o = yuzde_tam(c.ort as f32, dil);
                let t = yuzde_tam(c.tepe as f32, dil);
                self.cpu_blok
                    .deger
                    .set_text(&doldur(m.gecmis_ort_tepe, &[("ort", &o), ("tepe", &t)]));
                flow_oge_gorunurlugu(&self.cpu_blok.kutu, true);
            }
            None => flow_oge_gorunurlugu(&self.cpu_blok.kutu, false),
        }

        match ozet.bellek_yuzde {
            Some(b) => {
                let o = yuzde_tam(b.ort as f32, dil);
                let t = yuzde_tam(b.tepe as f32, dil);
                self.bellek_blok
                    .deger
                    .set_text(&doldur(m.gecmis_ort_tepe, &[("ort", &o), ("tepe", &t)]));
                flow_oge_gorunurlugu(&self.bellek_blok.kutu, true);
            }
            None => flow_oge_gorunurlugu(&self.bellek_blok.kutu, false),
        }

        match ozet.en_yuksek_sicaklik_c {
            Some(s) => {
                self.sicaklik_blok.deger.set_text(&sicaklik(s as f32));
                flow_oge_gorunurlugu(&self.sicaklik_blok.kutu, true);
            }
            None => flow_oge_gorunurlugu(&self.sicaklik_blok.kutu, false),
        }

        let en_yogun_ms = ozet
            .en_yogun_indeks
            .and_then(|i| yuklenen.kayitlar.get(i))
            .map(|z| z.kayit.zaman_ms);
        self.en_yogun_zaman_ms.set(en_yogun_ms);
        self.en_yogun_dugme.set_sensitive(en_yogun_ms.is_some());

        if let Ok(mut gv) = self.grafik_veri.try_borrow_mut() {
            gv.veri_surumu = gv.veri_surumu.wrapping_add(1);
            gv.aralik = aralik;
            gv.bas_ms = bas_ms;
            gv.son_ms = simdi_ms;
            gv.gpu_anahtarlari = yuklenen.gpu_anahtarlari;
            gv.birlesik = yuklenen.birlesik;
            gv.ros_var = yuklenen.ros_var;
            gv.ros_olaylari = yuklenen.ros_olaylari;
            gv.kayitlar = yuklenen.kayitlar;
            if let Some(eski_ms) = gv.secilen_ms {
                if eski_ms >= bas_ms && eski_ms <= simdi_ms {
                    gv.secim_sonucu = Some(en_yakin_kayit(&gv.kayitlar, eski_ms, &ayar.kara_kutu));
                } else {
                    gv.secilen_ms = None;
                    gv.secim_sonucu = None;
                }
            }
        }

        if let Ok(gv) = self.grafik_veri.try_borrow() {
            self.grafikler.baslik_degerlerini_guncelle(&gv);
            self.secilen_an.guncelle(
                &gv.kayitlar,
                gv.secilen_ms,
                gv.secim_sonucu,
                gv.ros_var,
                &gv.ros_olaylari,
                ayar,
            );
        }
        self.grafikler.ciz();
    }

    pub fn secimi_uygula(&self, hedef_ms: Option<u64>, ayar: &Ayar) {
        if let Ok(mut gv) = self.grafik_veri.try_borrow_mut() {
            match hedef_ms {
                Some(ms) => {
                    let sonuc = en_yakin_kayit(&gv.kayitlar, ms, &ayar.kara_kutu);
                    let gosterim_ms = match sonuc {
                        SecimSonucu::Kayit(i) => {
                            gv.kayitlar.get(i).map(|z| z.kayit.zaman_ms).unwrap_or(ms)
                        }
                        SecimSonucu::Bosluk => ms,
                    };
                    gv.secilen_ms = Some(gosterim_ms);
                    gv.secim_sonucu = Some(sonuc);
                }
                None => {
                    gv.secilen_ms = None;
                    gv.secim_sonucu = None;
                }
            }
        }

        if let Ok(gv) = self.grafik_veri.try_borrow() {
            self.grafikler.baslik_degerlerini_guncelle(&gv);
            self.secilen_an.guncelle(
                &gv.kayitlar,
                gv.secilen_ms,
                gv.secim_sonucu,
                gv.ros_var,
                &gv.ros_olaylari,
                ayar,
            );
        }
        self.grafikler.ciz();
    }

    pub fn klavye_isle(&self, komut: KlavyeKomutu, genislik: i32, ayar: &Ayar) {
        if matches!(komut, KlavyeKomutu::Temizle) {
            self.secimi_uygula(None, ayar);
            return;
        }
        let hedef_ms = self.grafik_veri.try_borrow().ok().and_then(|gv| {
            klavye_hedef_ms(
                &gv.kayitlar,
                gv.secim_sonucu,
                gv.secilen_ms,
                komut,
                genislik,
            )
        });
        if hedef_ms.is_some() {
            self.secimi_uygula(hedef_ms, ayar);
        }
    }
}
