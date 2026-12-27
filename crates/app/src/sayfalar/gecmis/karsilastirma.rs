//! Geçmiş sayfasının "Karşılaştır" kipi arayüzü.
//!
//! Düzen: hazır/özel aralık seçimi -> Sonuç (belirgin farklar ya da yetersiz veri)
//! -> Ölçümler tablosu -> Öne çıkan programlar.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use gtk::glib;

use ortak::kayit::ProgramFarki;
use ortak::metin::{doldur, metin, Dil, Metin};

use crate::kara_kutu::{bellek_yuzde, gpu_kaydi_bul};
use crate::kara_kutu::karsilastirma::{
    hazir_aralik_hesapla, ozel_gun_dilimi, FarkOlcusu, HazirSecim, KarsilastirmaAraligi,
    KarsilastirmaSonucu, OzelAralikHatasi,
};
use crate::sayfalar::gecmis::bicimle::kapali_not_kutusu;
use crate::sayfalar::gecmis::kars_bicim::{
    bayt_fark_yazi, belirgin_yon, fark_cumlesi, gpu_anahtarlari_birlestir, hiz_fark_yazi,
    olcum_satiri, ort_tepe_bayt_yazi, ort_tepe_hiz_yazi, ort_tepe_sicaklik_yazi,
    ort_tepe_yuzde_yazi, program_fark_satiri, puan_fark_yazi, sicaklik_fark_yazi, sure_veya_yok,
};
use crate::sayfalar::kart_kutusu;

const SON_GUN_SAYISI: u32 = 30;
const EN_COK_PROGRAM: usize = 10;

struct OzelDilimSecici {
    kutu: gtk::Box,
    gun: gtk::DropDown,
    bas_saat: gtk::SpinButton,
    bas_dk: gtk::SpinButton,
    bit_saat: gtk::SpinButton,
    bit_dk: gtk::SpinButton,
}

impl OzelDilimSecici {
    fn yeni(baslik: &str, m: &'static Metin, gun_listesi: &[String]) -> Self {
        let kutu = gtk::Box::new(gtk::Orientation::Vertical, 6);
        kutu.set_hexpand(true);

        let baslik_et = gtk::Label::new(None);
        baslik_et.set_text(baslik);
        baslik_et.set_xalign(0.0);
        baslik_et.add_css_class("kart-baslik");
        kutu.append(&baslik_et);

        let gun_satir = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let gun_et = gtk::Label::new(None);
        gun_et.set_text(m.kars_gun);
        gun_et.set_xalign(0.0);
        gun_et.add_css_class("soluk-yazi");

        let str_refs: Vec<&str> = gun_listesi.iter().map(String::as_str).collect();
        let gun = gtk::DropDown::from_strings(&str_refs);
        gun.set_hexpand(true);
        gun_satir.append(&gun_et);
        gun_satir.append(&gun);
        kutu.append(&gun_satir);

        let (bas_satir, bas_saat, bas_dk) = saat_dakika_satiri(m.kars_baslangic);
        let (bit_satir, bit_saat, bit_dk) = saat_dakika_satiri(m.kars_bitis);
        kutu.append(&bas_satir);
        kutu.append(&bit_satir);

        Self {
            kutu,
            gun,
            bas_saat,
            bas_dk,
            bit_saat,
            bit_dk,
        }
    }

    fn gunleri_yenile(&self, gun_listesi: &[String]) {
        let onceki = self.gun.selected();
        let str_refs: Vec<&str> = gun_listesi.iter().map(String::as_str).collect();
        let model = gtk::StringList::new(&str_refs);
        self.gun.set_model(Some(&model));
        if onceki < gun_listesi.len() as u32 {
            self.gun.set_selected(onceki);
        }
    }

    fn degerleri_ayarla(&self, gun_geriye: u32, bas_s: i32, bas_d: i32, bit_s: i32, bit_d: i32) {
        self.gun.set_selected(gun_geriye.min(SON_GUN_SAYISI - 1));
        self.bas_saat.set_value(f64::from(bas_s));
        self.bas_dk.set_value(f64::from(bas_d));
        self.bit_saat.set_value(f64::from(bit_s));
        self.bit_dk.set_value(f64::from(bit_d));
    }

    fn dilimi_oku(
        &self,
        simdi: &glib::DateTime,
    ) -> Result<crate::kara_kutu::karsilastirma::ZamanDilimi, OzelAralikHatasi> {
        let gun_geriye = self.gun.selected();
        ozel_gun_dilimi(
            simdi,
            gun_geriye,
            self.bas_saat.value_as_int(),
            self.bas_dk.value_as_int(),
            self.bit_saat.value_as_int(),
            self.bit_dk.value_as_int(),
        )
    }
}

fn saat_dakika_satiri(etiket: &str) -> (gtk::Box, gtk::SpinButton, gtk::SpinButton) {
    // Etiket üstte, iki haneli saat/dakika seçicileri altta: 360 px dar pencerede taşmaz.
    let kapsayici = gtk::Box::new(gtk::Orientation::Vertical, 3);
    let et = gtk::Label::new(None);
    et.set_text(etiket);
    et.set_xalign(0.0);
    et.add_css_class("soluk-yazi");

    let satir = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    let saat = iki_haneli_spin(23.0);
    let iki_nokta = gtk::Label::new(None);
    iki_nokta.set_text(":");
    iki_nokta.add_css_class("sayisal");
    let dk = iki_haneli_spin(59.0);

    satir.append(&saat);
    satir.append(&iki_nokta);
    satir.append(&dk);

    kapsayici.append(&et);
    kapsayici.append(&satir);
    (kapsayici, saat, dk)
}

fn iki_haneli_spin(ust: f64) -> gtk::SpinButton {
    let spin = gtk::SpinButton::with_range(0.0, ust, 1.0);
    spin.set_numeric(true);
    spin.set_wrap(true);
    spin.set_width_chars(2);
    spin.connect_output(|s| {
        s.set_text(&format!("{:02}", s.value_as_int()));
        glib::Propagation::Stop
    });
    spin
}

fn son_gun_etiketleri(simdi: &glib::DateTime, dil: Dil, m: &'static Metin) -> Vec<String> {
    let mut liste = Vec::with_capacity(SON_GUN_SAYISI as usize);
    for geriye in 0..SON_GUN_SAYISI {
        if let Ok(dt) = simdi.add_days(-(geriye as i32)) {
            let ay_i = (dt.month() - 1).clamp(0, 11) as usize;
            let ay = m.gecmis_aylar.split(',').nth(ay_i).unwrap_or("");
            let yazi = match dil {
                Dil::Tr => format!("{} {ay}", dt.day_of_month()),
                Dil::En => format!("{ay} {}", dt.day_of_month()),
            };
            liste.push(yazi);
        }
    }
    liste
}

struct SecimDurumu {
    hazir: Cell<HazirSecim>,
    eski_secici: OzelDilimSecici,
    yeni_secici: OzelDilimSecici,
    secim_notu: gtk::Label,
    ozel_kutu: gtk::Box,
    hata_etiket: gtk::Label,
    gun_tarihi: RefCell<(i32, i32, i32)>,
}

fn secim_aciklamasi(secim: HazirSecim, m: &'static Metin) -> &'static str {
    match secim {
        HazirSecim::DunBugun => m.kars_dun_bugun_not,
        HazirSecim::Son1Saat => m.kars_son_1s_not,
        HazirSecim::Son7Gun => m.kars_son_7g_not,
        HazirSecim::Ozel => m.kars_ozel_not,
    }
}

fn aralik_etiketleri(secim: HazirSecim, m: &'static Metin) -> (&'static str, &'static str) {
    match secim {
        HazirSecim::DunBugun => (m.kars_dun_etiket, m.kars_bugun_etiket),
        HazirSecim::Son1Saat | HazirSecim::Son7Gun | HazirSecim::Ozel => {
            (m.kars_eski_etiket, m.kars_yeni_etiket)
        }
    }
}

pub struct KarsilastirmaGorunumu {
    pub kok: gtk::Box,
    dil: Dil,
    secim: Rc<SecimDurumu>,
    kapali_not_kutu: gtk::Box,
    durum_sayfa: adw::StatusPage,
    veri_kutu: gtk::Box,
    sonuc_liste: gtk::Box,
    tablo_liste: gtk::Box,
    sureler_etiket: gtk::Label,
    program_liste: gtk::Box,
}

impl KarsilastirmaGorunumu {
    pub fn yeni(dil: Dil, istek_tetikle: Rc<dyn Fn(KarsilastirmaAraligi)>) -> Self {
        let m = metin(dil);
        let kok = gtk::Box::new(gtk::Orientation::Vertical, 16);
        kok.set_visible(false);

        // 1. Hazır ve özel aralık seçici kartı
        let secici_kart = kart_kutusu(None);
        let hazir_akisi = gtk::FlowBox::new();
        hazir_akisi.set_selection_mode(gtk::SelectionMode::None);
        hazir_akisi.set_homogeneous(false);
        hazir_akisi.set_column_spacing(6);
        hazir_akisi.set_row_spacing(6);
        hazir_akisi.set_min_children_per_line(2);
        hazir_akisi.set_max_children_per_line(4);

        let secenekler = [
            (HazirSecim::DunBugun, m.kars_dun_bugun),
            (HazirSecim::Son1Saat, m.kars_son_1s),
            (HazirSecim::Son7Gun, m.kars_son_7g),
            (HazirSecim::Ozel, m.kars_ozel),
        ];
        let mut ilk_dugme: Option<gtk::ToggleButton> = None;
        let mut hazir_dugmeler = Vec::with_capacity(secenekler.len());
        for (tur, etiket) in secenekler {
            let dugme = gtk::ToggleButton::with_label(etiket);
            dugme.add_css_class("kars-secim-dugme");
            dugme.set_hexpand(true);
            if let Some(ref grup) = ilk_dugme {
                dugme.set_group(Some(grup));
            } else {
                ilk_dugme = Some(dugme.clone());
            }
            dugme.set_active(tur == HazirSecim::DunBugun);
            hazir_akisi.insert(&dugme, -1);
            hazir_dugmeler.push((tur, dugme));
        }
        secici_kart.append(&hazir_akisi);

        let secim_notu = gtk::Label::new(None);
        secim_notu.set_text(secim_aciklamasi(HazirSecim::DunBugun, m));
        secim_notu.set_xalign(0.0);
        secim_notu.set_wrap(true);
        secim_notu.add_css_class("soluk-yazi");
        secici_kart.append(&secim_notu);

        // Özel aralık paneli
        let simdi = glib::DateTime::now_local().ok();
        let gun_listesi = simdi
            .as_ref()
            .map(|dt| son_gun_etiketleri(dt, dil, m))
            .unwrap_or_default();

        let ozel_kutu = gtk::Box::new(gtk::Orientation::Vertical, 10);
        ozel_kutu.set_visible(false);

        let ozel_akisi = gtk::FlowBox::new();
        ozel_akisi.set_selection_mode(gtk::SelectionMode::None);
        ozel_akisi.set_homogeneous(true);
        ozel_akisi.set_column_spacing(16);
        ozel_akisi.set_row_spacing(12);
        ozel_akisi.set_min_children_per_line(1);
        ozel_akisi.set_max_children_per_line(2);

        let eski_secici = OzelDilimSecici::yeni(m.kars_eski_aralik, m, &gun_listesi);
        let yeni_secici = OzelDilimSecici::yeni(m.kars_yeni_aralik, m, &gun_listesi);
        match simdi.as_ref() {
            Some(dt) if !(dt.hour() == 0 && dt.minute() == 0) => {
                let h = dt.hour();
                let d = dt.minute();
                eski_secici.degerleri_ayarla(1, 0, 0, h, d);
                yeni_secici.degerleri_ayarla(0, 0, 0, h, d);
            }
            _ => {
                eski_secici.degerleri_ayarla(2, 9, 0, 18, 0);
                yeni_secici.degerleri_ayarla(1, 9, 0, 18, 0);
            }
        }

        ozel_akisi.insert(&eski_secici.kutu, -1);
        ozel_akisi.insert(&yeni_secici.kutu, -1);
        ozel_kutu.append(&ozel_akisi);

        let ozel_alt = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        let uygula_dugme = gtk::Button::with_label(m.kars_uygula);
        uygula_dugme.add_css_class("suggested-action");
        let hata_etiket = gtk::Label::new(None);
        hata_etiket.set_xalign(0.0);
        hata_etiket.set_wrap(true);
        hata_etiket.set_hexpand(true);
        hata_etiket.add_css_class("durum-uyari");
        hata_etiket.set_visible(false);
        ozel_alt.append(&uygula_dugme);
        ozel_alt.append(&hata_etiket);
        ozel_kutu.append(&ozel_alt);

        secici_kart.append(&ozel_kutu);
        kok.append(&secici_kart);

        // Kayıt kapalı ama eski kayıt varsa gösterilen sakin üst not
        let kapali_not_kutu = kapali_not_kutusu(m);
        kok.append(&kapali_not_kutu);

        // Durum ekranı (yükleniyor / kayıt yok / hata)
        let durum_sayfa = adw::StatusPage::builder()
            .icon_name("document-open-recent-symbolic")
            .title(m.gecmis_yukleniyor)
            .vexpand(true)
            .build();
        kok.append(&durum_sayfa);

        // Sonuçlar: 1) Sonuç, 2) Ölçümler tablosu, 3) Programlar
        let veri_kutu = gtk::Box::new(gtk::Orientation::Vertical, 16);
        veri_kutu.set_visible(false);

        let sonuc_kart = kart_kutusu(Some(m.kars_sonuc_baslik));
        let sonuc_liste = gtk::Box::new(gtk::Orientation::Vertical, 6);
        sonuc_kart.append(&sonuc_liste);
        veri_kutu.append(&sonuc_kart);

        let tablo_kart = kart_kutusu(Some(m.kars_tablo_baslik));
        let tablo_liste = gtk::Box::new(gtk::Orientation::Vertical, 8);
        tablo_kart.append(&tablo_liste);
        let sureler_etiket = gtk::Label::new(None);
        sureler_etiket.set_xalign(0.0);
        sureler_etiket.set_wrap(true);
        sureler_etiket.add_css_class("soluk-yazi");
        tablo_kart.append(&sureler_etiket);
        veri_kutu.append(&tablo_kart);

        let program_kart = kart_kutusu(Some(m.gecmis_an_programlar_baslik));
        let program_not = gtk::Label::new(None);
        program_not.set_text(m.kars_programlar_not);
        program_not.set_xalign(0.0);
        program_not.set_wrap(true);
        program_not.add_css_class("soluk-yazi");
        program_kart.append(&program_not);
        let program_liste = gtk::Box::new(gtk::Orientation::Vertical, 8);
        program_kart.append(&program_liste);
        veri_kutu.append(&program_kart);

        kok.append(&veri_kutu);

        let secim = Rc::new(SecimDurumu {
            hazir: Cell::new(HazirSecim::DunBugun),
            eski_secici,
            yeni_secici,
            secim_notu,
            ozel_kutu,
            hata_etiket,
            gun_tarihi: RefCell::new(
                simdi
                    .as_ref()
                    .map_or((0, 0, 0), |dt| (dt.year(), dt.month(), dt.day_of_month())),
            ),
        });

        for (tur, dugme) in hazir_dugmeler {
            let s = secim.clone();
            let cb = istek_tetikle.clone();
            dugme.connect_toggled(move |d| {
                if !d.is_active() {
                    return;
                }
                if s.hazir.get() == tur {
                    return;
                }
                s.hazir.set(tur);
                s.secim_notu.set_text(secim_aciklamasi(tur, m));
                s.ozel_kutu.set_visible(tur == HazirSecim::Ozel);
                s.hata_etiket.set_visible(false);
                if tur == HazirSecim::Ozel {
                    gun_listesini_guncelle(&s, dil, m);
                }
                match secimden_aralik_hesapla(&s) {
                    Ok(aralik) => cb(aralik),
                    Err(hata) => ozel_hata_goster(&s.hata_etiket, hata, m),
                }
            });
        }

        {
            let s = secim.clone();
            let cb = istek_tetikle;
            uygula_dugme.connect_clicked(move |_| {
                gun_listesini_guncelle(&s, dil, m);
                match secimden_aralik_hesapla(&s) {
                    Ok(aralik) => {
                        s.hata_etiket.set_visible(false);
                        cb(aralik);
                    }
                    Err(hata) => ozel_hata_goster(&s.hata_etiket, hata, m),
                }
            });
        }

        Self {
            kok,
            dil,
            secim,
            kapali_not_kutu,
            durum_sayfa,
            veri_kutu,
            sonuc_liste,
            tablo_liste,
            sureler_etiket,
            program_liste,
        }
    }

    pub fn aralik_hesapla(&self) -> Result<KarsilastirmaAraligi, OzelAralikHatasi> {
        let m = metin(self.dil);
        gun_listesini_guncelle(&self.secim, self.dil, m);
        let sonuc = secimden_aralik_hesapla(&self.secim);
        match sonuc {
            Ok(a) => {
                self.secim.hata_etiket.set_visible(false);
                Ok(a)
            }
            Err(h) => {
                ozel_hata_goster(&self.secim.hata_etiket, h, m);
                Err(h)
            }
        }
    }

    pub fn yukleniyor_goster(&self) {
        let m = metin(self.dil);
        self.kapali_not_kutu.set_visible(false);
        self.veri_kutu.set_visible(false);
        self.durum_sayfa.set_title(m.gecmis_yukleniyor);
        self.durum_sayfa.set_description(None);
        self.durum_sayfa.set_visible(true);
    }

    pub fn okuyucu_hatasi_goster(&self, hata: &str) {
        let m = metin(self.dil);
        self.kapali_not_kutu.set_visible(false);
        self.veri_kutu.set_visible(false);
        self.durum_sayfa.set_title(m.gecmis_okuyucu_hata_baslik);
        self.durum_sayfa.set_description(Some(hata));
        self.durum_sayfa.set_visible(true);
    }

    pub fn sonucu_goster(&self, sonuc: &KarsilastirmaSonucu) {
        let m = metin(self.dil);
        if sonuc.hic_dosya_yok {
            self.kapali_not_kutu.set_visible(false);
            self.veri_kutu.set_visible(false);
            if sonuc.kayit_kapali_notu {
                self.durum_sayfa.set_title(m.gecmis_kapali_baslik);
                self.durum_sayfa
                    .set_description(Some(m.gecmis_kapali_aciklama));
            } else {
                self.durum_sayfa.set_title(m.gecmis_kayit_yok_baslik);
                self.durum_sayfa
                    .set_description(Some(m.gecmis_kayit_yok_aciklama));
            }
            self.durum_sayfa.set_visible(true);
            return;
        }

        self.kapali_not_kutu.set_visible(sonuc.kayit_kapali_notu);
        self.durum_sayfa.set_visible(false);
        self.veri_kutu.set_visible(true);

        self.sonuc_kartini_doldur(sonuc);
        self.tablo_kartini_doldur(sonuc);
        self.program_kartini_doldur(&sonuc.karsilastirma.programlar);
    }

    fn sonuc_kartini_doldur(&self, sonuc: &KarsilastirmaSonucu) {
        kutu_temizle(&self.sonuc_liste);
        let m = metin(self.dil);

        if !sonuc.yeterli_veri {
            let (eski_ad, yeni_ad) = aralik_etiketleri(self.secim.hazir.get(), m);
            let eski_s = sure_veya_yok(sonuc.birinci_sure_ms, self.dil, m);
            let yeni_s = sure_veya_yok(sonuc.ikinci_sure_ms, self.dil, m);
            let et = gtk::Label::new(None);
            et.set_text(&doldur(
                m.kars_yetersiz_veri,
                &[
                    ("eski_ad", eski_ad),
                    ("eski", &eski_s),
                    ("yeni_ad", yeni_ad),
                    ("yeni", &yeni_s),
                ],
            ));
            et.set_xalign(0.0);
            et.set_wrap(true);
            self.sonuc_liste.append(&et);
            return;
        }

        if sonuc.farklar.is_empty() {
            let et = gtk::Label::new(None);
            et.set_text(m.kars_belirgin_fark_yok);
            et.set_xalign(0.0);
            et.set_wrap(true);
            self.sonuc_liste.append(&et);
            return;
        }

        for fark in &sonuc.farklar {
            let cumle = fark_cumlesi(fark, self.dil, m);
            let et = gtk::Label::new(None);
            et.set_text(&cumle);
            et.set_xalign(0.0);
            et.set_wrap(true);
            et.add_css_class("sayisal");
            self.sonuc_liste.append(&et);
        }
    }

    fn tablo_kartini_doldur(&self, sonuc: &KarsilastirmaSonucu) {
        kutu_temizle(&self.tablo_liste);
        let m = metin(self.dil);
        let (eski_ad, yeni_ad) = aralik_etiketleri(self.secim.hazir.get(), m);
        let a = sonuc.karsilastirma.birinci.as_ref();
        let b = sonuc.karsilastirma.ikinci.as_ref();
        let mut satir_eklendi = false;

        let mut ekle = |ad: &str,
                        eski: Option<String>,
                        yeni: Option<String>,
                        fark_yazi: String,
                        vurgulu: Option<bool>| {
            if satir_eklendi {
                self.tablo_liste
                    .append(&gtk::Separator::new(gtk::Orientation::Horizontal));
            }
            satir_eklendi = true;
            self.tablo_liste.append(&olcum_satiri(
                ad,
                eski_ad,
                yeni_ad,
                eski.as_deref(),
                yeni.as_deref(),
                &fark_yazi,
                vurgulu,
            ));
        };

        // CPU
        let cpu_a = a.and_then(|k| k.cpu);
        let cpu_b = b.and_then(|k| k.cpu);
        ekle(
            m.sayfa_cpu,
            cpu_a.map(|d| ort_tepe_yuzde_yazi(d, self.dil, m)),
            cpu_b.map(|d| ort_tepe_yuzde_yazi(d, self.dil, m)),
            puan_fark_yazi(cpu_a.map(|d| d.ort), cpu_b.map(|d| d.ort), self.dil, m, false),
            belirgin_yon(&sonuc.farklar, |o| matches!(o, FarkOlcusu::Cpu)),
        );

        // GPU(lar) — kart başına (ad + aynı ad sırası ile; sıra değişse de karışmaz)
        let gpular = gpu_anahtarlari_birlestir(a, b);
        let coklu_gpu = gpular.len() > 1;
        let gpu_gorunen_ad = |sira: usize, ad: &str| -> String {
            let temiz = ad.trim();
            if temiz.is_empty() {
                format!("GPU {}", sira + 1)
            } else if gpular.iter().filter(|(_, d)| d == ad).count() > 1 {
                format!("{temiz} #{}", sira + 1)
            } else {
                temiz.to_owned()
            }
        };
        for (sira, ad) in &gpular {
            let ga = a
                .and_then(|k| gpu_kaydi_bul(&k.gpular, *sira, ad))
                .and_then(|g| g.kullanim);
            let gb = b
                .and_then(|k| gpu_kaydi_bul(&k.gpular, *sira, ad))
                .and_then(|g| g.kullanim);
            if ga.is_some() || gb.is_some() {
                let baslik = if coklu_gpu {
                    gpu_gorunen_ad(*sira, ad)
                } else {
                    m.sayfa_gpu.to_owned()
                };
                ekle(
                    &baslik,
                    ga.map(|d| ort_tepe_yuzde_yazi(d, self.dil, m)),
                    gb.map(|d| ort_tepe_yuzde_yazi(d, self.dil, m)),
                    puan_fark_yazi(ga.map(|d| d.ort), gb.map(|d| d.ort), self.dil, m, false),
                    belirgin_yon(&sonuc.farklar, |o| {
                        matches!(o, FarkOlcusu::Gpu { sira: s, ad: a_ad, .. } if s == sira && a_ad == ad)
                    }),
                );
            }
        }

        // Bellek (% ram/ram_toplam)
        let ram_a = a.and_then(bellek_yuzde);
        let ram_b = b.and_then(bellek_yuzde);
        ekle(
            m.sayfa_bellek,
            ram_a.map(|d| ort_tepe_yuzde_yazi(d, self.dil, m)),
            ram_b.map(|d| ort_tepe_yuzde_yazi(d, self.dil, m)),
            puan_fark_yazi(ram_a.map(|d| d.ort), ram_b.map(|d| d.ort), self.dil, m, false),
            belirgin_yon(&sonuc.farklar, |o| matches!(o, FarkOlcusu::Bellek)),
        );

        // CPU sıcaklığı
        let cs_a = a.and_then(|k| k.cpu_sicaklik_c);
        let cs_b = b.and_then(|k| k.cpu_sicaklik_c);
        if cs_a.is_some() || cs_b.is_some() {
            ekle(
                m.kars_cpu_sicaklik_ad,
                cs_a.map(|d| ort_tepe_sicaklik_yazi(d, m)),
                cs_b.map(|d| ort_tepe_sicaklik_yazi(d, m)),
                sicaklik_fark_yazi(cs_a.map(|d| d.ort), cs_b.map(|d| d.ort)),
                belirgin_yon(&sonuc.farklar, |o| matches!(o, FarkOlcusu::CpuSicaklik)),
            );
        }

        // GPU sıcaklığı (kart başına)
        for (sira, ad) in &gpular {
            let gsa = a
                .and_then(|k| gpu_kaydi_bul(&k.gpular, *sira, ad))
                .and_then(|g| g.sicaklik_c);
            let gsb = b
                .and_then(|k| gpu_kaydi_bul(&k.gpular, *sira, ad))
                .and_then(|g| g.sicaklik_c);
            if gsa.is_some() || gsb.is_some() {
                let baslik = if coklu_gpu {
                    let gorunen = gpu_gorunen_ad(*sira, ad);
                    doldur(m.kars_gpu_kart_sicaklik_ad, &[("kart", &gorunen)])
                } else {
                    m.kars_gpu_sicaklik_ad.to_owned()
                };
                ekle(
                    &baslik,
                    gsa.map(|d| ort_tepe_sicaklik_yazi(d, m)),
                    gsb.map(|d| ort_tepe_sicaklik_yazi(d, m)),
                    sicaklik_fark_yazi(gsa.map(|d| d.ort), gsb.map(|d| d.ort)),
                    belirgin_yon(&sonuc.farklar, |o| {
                        matches!(o, FarkOlcusu::GpuSicaklik { sira: s, ad: a_ad, .. } if s == sira && a_ad == ad)
                    }),
                );
            }
        }

        // Disk okuma / yazma
        let do_a = a.and_then(|k| k.disk_okuma_sn);
        let do_b = b.and_then(|k| k.disk_okuma_sn);
        ekle(
            m.kars_disk_okuma_ad,
            do_a.map(|d| ort_tepe_hiz_yazi(d, self.dil, m)),
            do_b.map(|d| ort_tepe_hiz_yazi(d, self.dil, m)),
            hiz_fark_yazi(do_a.map(|d| d.ort), do_b.map(|d| d.ort), self.dil),
            belirgin_yon(&sonuc.farklar, |o| matches!(o, FarkOlcusu::DiskOkuma)),
        );

        let dy_a = a.and_then(|k| k.disk_yazma_sn);
        let dy_b = b.and_then(|k| k.disk_yazma_sn);
        ekle(
            m.kars_disk_yazma_ad,
            dy_a.map(|d| ort_tepe_hiz_yazi(d, self.dil, m)),
            dy_b.map(|d| ort_tepe_hiz_yazi(d, self.dil, m)),
            hiz_fark_yazi(dy_a.map(|d| d.ort), dy_b.map(|d| d.ort), self.dil),
            belirgin_yon(&sonuc.farklar, |o| matches!(o, FarkOlcusu::DiskYazma)),
        );

        // Ağ indirme / yükleme (veri varsa)
        let ai_a = a.and_then(|k| k.ag_indirme_sn);
        let ai_b = b.and_then(|k| k.ag_indirme_sn);
        if ai_a.is_some() || ai_b.is_some() {
            ekle(
                m.ag_indirme_hizi,
                ai_a.map(|d| ort_tepe_hiz_yazi(d, self.dil, m)),
                ai_b.map(|d| ort_tepe_hiz_yazi(d, self.dil, m)),
                hiz_fark_yazi(ai_a.map(|d| d.ort), ai_b.map(|d| d.ort), self.dil),
                None,
            );
        }
        let ay_a = a.and_then(|k| k.ag_yukleme_sn);
        let ay_b = b.and_then(|k| k.ag_yukleme_sn);
        if ay_a.is_some() || ay_b.is_some() {
            ekle(
                m.ag_yukleme_hizi,
                ay_a.map(|d| ort_tepe_hiz_yazi(d, self.dil, m)),
                ay_b.map(|d| ort_tepe_hiz_yazi(d, self.dil, m)),
                hiz_fark_yazi(ay_a.map(|d| d.ort), ay_b.map(|d| d.ort), self.dil),
                None,
            );
        }

        // Takas (varsa)
        let tk_a = a.and_then(|k| k.takas);
        let tk_b = b.and_then(|k| k.takas);
        if tk_a.is_some() || tk_b.is_some() {
            ekle(
                m.gecmis_an_takas,
                tk_a.map(|d| ort_tepe_bayt_yazi(d, self.dil, m)),
                tk_b.map(|d| ort_tepe_bayt_yazi(d, self.dil, m)),
                bayt_fark_yazi(tk_a.map(|d| d.ort), tk_b.map(|d| d.ort), self.dil),
                None,
            );
        }

        let eski_s = sure_veya_yok(sonuc.birinci_sure_ms, self.dil, m);
        let yeni_s = sure_veya_yok(sonuc.ikinci_sure_ms, self.dil, m);
        self.sureler_etiket.set_text(&doldur(
            m.kars_kaydedilen_sureler,
            &[
                ("eski_ad", eski_ad),
                ("eski", &eski_s),
                ("yeni_ad", yeni_ad),
                ("yeni", &yeni_s),
            ],
        ));
    }

    fn program_kartini_doldur(&self, programlar: &[ProgramFarki]) {
        kutu_temizle(&self.program_liste);
        let m = metin(self.dil);
        if programlar.is_empty() {
            let bos = gtk::Label::new(None);
            bos.set_text(m.kars_programlar_bos);
            bos.set_xalign(0.0);
            bos.set_wrap(true);
            bos.add_css_class("soluk-yazi");
            self.program_liste.append(&bos);
            return;
        }

        for (indeks, p) in programlar.iter().take(EN_COK_PROGRAM).enumerate() {
            if indeks > 0 {
                self.program_liste
                    .append(&gtk::Separator::new(gtk::Orientation::Horizontal));
            }
            self.program_liste
                .append(&program_fark_satiri(p, self.dil, m));
        }
    }
}

fn secimden_aralik_hesapla(s: &SecimDurumu) -> Result<KarsilastirmaAraligi, OzelAralikHatasi> {
    let simdi = glib::DateTime::now_local()
        .map_err(|_| OzelAralikHatasi::BitisBaslangictanOnce)?;
    match s.hazir.get() {
        HazirSecim::Ozel => {
            let birinci = s.eski_secici.dilimi_oku(&simdi)?;
            let ikinci = s.yeni_secici.dilimi_oku(&simdi)?;
            Ok(KarsilastirmaAraligi { birinci, ikinci })
        }
        sec => Ok(hazir_aralik_hesapla(sec, &simdi)),
    }
}

fn gun_listesini_guncelle(s: &SecimDurumu, dil: Dil, m: &'static Metin) {
    let Ok(simdi) = glib::DateTime::now_local() else {
        return;
    };
    let bugun = (simdi.year(), simdi.month(), simdi.day_of_month());
    if let Ok(mut kayitli) = s.gun_tarihi.try_borrow_mut() {
        if *kayitli == bugun {
            return;
        }
        *kayitli = bugun;
    } else {
        return;
    }
    let gunler = son_gun_etiketleri(&simdi, dil, m);
    s.eski_secici.gunleri_yenile(&gunler);
    s.yeni_secici.gunleri_yenile(&gunler);
}

fn ozel_hata_goster(etiket: &gtk::Label, hata: OzelAralikHatasi, m: &'static Metin) {
    let yazi = match hata {
        OzelAralikHatasi::BitisBaslangictanOnce => m.kars_hata_bitis_once,
        OzelAralikHatasi::Gelecekte => m.kars_hata_gelecek,
    };
    etiket.set_text(yazi);
    etiket.set_visible(true);
}

fn kutu_temizle(kutu: &gtk::Box) {
    while let Some(cocuk) = kutu.first_child() {
        kutu.remove(&cocuk);
    }
}
