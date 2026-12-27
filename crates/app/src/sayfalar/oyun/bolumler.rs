//! Oyun sayfası alt kartları:
//! - 3. Oyun raporu kartı (süre, ortalama, %1 low, en uzun kare, en uzun 20 takılma)
//! - 4. Nasıl kullanılır kartı (MangoHud durumu, kurulum/Steam/kabuk komut kopyalama)
//! - 5. Oyun kayıtlarını sil kartı (`gtk::MessageDialog` onaylı)

use std::cell::Cell;
use std::rc::Rc;

use adw::prelude::*;
use gtk::{glib, pango};

use ortak::metin::{doldur, metin, Dil, Metin};
use oyun::rapor::TakilmaKaydi;
use oyun::yonerge::{Baslatma, MangoHud};

use crate::bicim::{bayt, sure};
use crate::oyun_durum::{
    dakika_saniye_bicimle, fps_bicimle, kanit_satiri, mangohud_aciklamasi, neden_cumlesi,
    oyun_kayit_klasoru, yol_hatasi_metni, HazirOyunRaporu, KayitOzeti, EN_COK_RAPOR_TAKILMA,
    KAYIT_GECIKME_SN, MANGOHUD_KURULUM_KOMUTU,
};
use crate::robotik_durum::ms_bicimle;
use crate::sayfalar::{flow_oge_gorunurlugu, kart_kutusu, MetrikBlok};

pub struct RaporKarti {
    pub kok: gtk::Box,
    oyun_etiket: gtk::Label,
    eksik_not: gtk::Label,
    sistem_yok_not: gtk::Label,
    sure_blok: MetrikBlok,
    ort_blok: MetrikBlok,
    low1_blok: MetrikBlok,
    en_uzun_blok: MetrikBlok,
    takilma_yok_etiket: gtk::Label,
    takilma_liste: gtk::Box,
    dil: Dil,
}

impl RaporKarti {
    pub fn yeni(dil: Dil) -> Self {
        let m = metin(dil);
        let kok = kart_kutusu(None);
        kok.set_visible(false);

        let ust = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let baslik = gtk::Label::new(None);
        baslik.set_text(m.oyun_rapor_baslik);
        baslik.set_xalign(0.0);
        baslik.add_css_class("kart-baslik");

        let oyun_etiket = gtk::Label::new(None);
        oyun_etiket.set_xalign(1.0);
        oyun_etiket.set_hexpand(true);
        oyun_etiket.set_ellipsize(pango::EllipsizeMode::End);
        oyun_etiket.add_css_class("soluk-yazi");

        ust.append(&baslik);
        ust.append(&oyun_etiket);
        kok.append(&ust);

        let eksik_not = gtk::Label::new(None);
        eksik_not.set_text(m.oyun_rapor_eksik_not);
        eksik_not.set_xalign(0.0);
        eksik_not.set_wrap(true);
        eksik_not.add_css_class("soluk-yazi");
        eksik_not.set_visible(false);
        kok.append(&eksik_not);

        let sistem_yok_not = gtk::Label::new(None);
        sistem_yok_not.set_text(m.oyun_rapor_sistem_yok);
        sistem_yok_not.set_xalign(0.0);
        sistem_yok_not.set_wrap(true);
        sistem_yok_not.add_css_class("soluk-yazi");
        sistem_yok_not.set_visible(false);
        kok.append(&sistem_yok_not);

        let metrikler = gtk::FlowBox::new();
        metrikler.set_selection_mode(gtk::SelectionMode::None);
        metrikler.set_homogeneous(false);
        metrikler.set_column_spacing(18);
        metrikler.set_row_spacing(8);
        metrikler.set_min_children_per_line(1);
        metrikler.set_max_children_per_line(4);

        let sure_blok = MetrikBlok::yeni(m.oyun_rapor_sure);
        let ort_blok = MetrikBlok::yeni(m.oyun_ort_fps);
        let low1_blok = MetrikBlok::yeni(m.oyun_yuzde1_low);
        let en_uzun_blok = MetrikBlok::yeni(m.oyun_rapor_en_uzun_kare);

        metrikler.insert(&sure_blok.kutu, -1);
        metrikler.insert(&ort_blok.kutu, -1);
        metrikler.insert(&low1_blok.kutu, -1);
        metrikler.insert(&en_uzun_blok.kutu, -1);
        kok.append(&metrikler);

        kok.append(&gtk::Separator::new(gtk::Orientation::Horizontal));

        let takilma_baslik = gtk::Label::new(None);
        takilma_baslik.set_text(m.oyun_rapor_takilma_baslik);
        takilma_baslik.set_xalign(0.0);
        takilma_baslik.add_css_class("kenar-baslik");
        kok.append(&takilma_baslik);

        let takilma_yok_etiket = gtk::Label::new(None);
        takilma_yok_etiket.set_text(m.oyun_rapor_takilma_yok);
        takilma_yok_etiket.set_xalign(0.0);
        takilma_yok_etiket.set_wrap(true);
        takilma_yok_etiket.add_css_class("soluk-yazi");
        kok.append(&takilma_yok_etiket);

        let takilma_liste = gtk::Box::new(gtk::Orientation::Vertical, 8);
        kok.append(&takilma_liste);

        let takilma_not = gtk::Label::new(None);
        takilma_not.set_text(m.oyun_rapor_takilma_not);
        takilma_not.set_xalign(0.0);
        takilma_not.set_wrap(true);
        takilma_not.add_css_class("soluk-yazi");
        kok.append(&takilma_not);

        Self {
            kok,
            oyun_etiket,
            eksik_not,
            sistem_yok_not,
            sure_blok,
            ort_blok,
            low1_blok,
            en_uzun_blok,
            takilma_yok_etiket,
            takilma_liste,
            dil,
        }
    }

    pub fn guncelle(&self, hazir: Option<&HazirOyunRaporu>) {
        let Some(h) = hazir else {
            self.kok.set_visible(false);
            return;
        };
        let dil = self.dil;
        let m = metin(dil);
        let r = &h.rapor;

        self.kok.set_visible(true);
        self.oyun_etiket
            .set_text(r.oyun.as_deref().unwrap_or(m.oyun_ad_bilinmiyor));
        self.eksik_not.set_visible(r.eksik);
        self.sistem_yok_not.set_visible(!h.sistem_kaydi_var);

        self.sure_blok
            .deger
            .set_text(&sure((r.oturum.sure_ms / 1000).max(1), dil));
        self.ort_blok
            .deger
            .set_text(&format!("{} FPS", fps_bicimle(r.istatistik.ort_fps, dil)));
        match r.istatistik.dusuk_yuzde_1 {
            Some(v) => self
                .low1_blok
                .deger
                .set_text(&format!("{} FPS", fps_bicimle(v, dil))),
            None => self.low1_blok.deger.set_text("—"),
        }
        self.en_uzun_blok
            .deger
            .set_text(&ms_bicimle(r.istatistik.en_uzun_kare_ms, dil));

        while let Some(c) = self.takilma_liste.first_child() {
            self.takilma_liste.remove(&c);
        }

        if r.takilmalar.is_empty() {
            self.takilma_yok_etiket.set_visible(true);
            self.takilma_liste.set_visible(false);
            return;
        }
        self.takilma_yok_etiket.set_visible(false);
        self.takilma_liste.set_visible(true);

        // En uzun 20 takılmayı seç (en uzun en üstte)
        let mut sirali: Vec<&TakilmaKaydi> = r.takilmalar.iter().collect();
        sirali.sort_by(|a, b| {
            b.takilma
                .en_uzun_kare_ms
                .total_cmp(&a.takilma.en_uzun_kare_ms)
        });

        for t in sirali.into_iter().take(EN_COK_RAPOR_TAKILMA) {
            let satir = gtk::Box::new(gtk::Orientation::Vertical, 3);
            satir.add_css_class("neden-satir");

            let dk_sn = dakika_saniye_bicimle(t.takilma.baslangic_ns);
            let saat_ek = t
                .zaman_ms
                .and_then(saat_bicimle)
                .map(|s| format!(" ({s})"))
                .unwrap_or_default();
            let kare_s = ms_bicimle(t.takilma.en_uzun_kare_ms, dil);

            let ust = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            let zaman_etiket = gtk::Label::new(None);
            zaman_etiket.set_text(&format!("{dk_sn}{saat_ek}"));
            zaman_etiket.set_xalign(0.0);
            zaman_etiket.set_hexpand(true);
            zaman_etiket.add_css_class("kenar-baslik");
            zaman_etiket.add_css_class("sayisal");

            let kare_etiket = gtk::Label::new(None);
            kare_etiket.set_text(&kare_s);
            kare_etiket.set_xalign(1.0);
            kare_etiket.add_css_class("sayisal");
            kare_etiket.add_css_class("kenar-baslik");

            ust.append(&zaman_etiket);
            ust.append(&kare_etiket);
            satir.append(&ust);

            let neden_etiket = gtk::Label::new(None);
            neden_etiket.set_text(neden_cumlesi(t.neden, m));
            neden_etiket.set_xalign(0.0);
            neden_etiket.set_wrap(true);
            satir.append(&neden_etiket);

            if !t.kanit.is_empty() {
                let kanitlar: Vec<String> = t
                    .kanit
                    .iter()
                    .map(|k| kanit_satiri(*k, dil, m))
                    .collect();
                let kanit_etiket = gtk::Label::new(None);
                kanit_etiket.set_text(&kanitlar.join(" · "));
                kanit_etiket.set_xalign(0.0);
                kanit_etiket.set_wrap(true);
                kanit_etiket.add_css_class("soluk-yazi");
                kanit_etiket.add_css_class("sayisal");
                satir.append(&kanit_etiket);
            }

            self.takilma_liste.append(&satir);
        }
    }
}

/// Verilen MangoHud durumunda indirme/güncelleme için panoya kopyalanacak adres (yoksa `None`).
pub fn mangohud_kopyalanacak_adres(mh: MangoHud) -> Option<&'static str> {
    match mh {
        MangoHud::Yok | MangoHud::CanliYok(_) => Some(MANGOHUD_KURULUM_KOMUTU),
        MangoHud::SurumBilinmiyor | MangoHud::Uygun(_) => None,
    }
}

pub struct NasilKullanilirKarti {
    pub kok: gtk::Box,
    durum_etiket: gtk::Label,
    kurulum_kutu: gtk::Box,
    kurulum_komut: gtk::Label,
    kopyalanacak: Rc<Cell<Option<&'static str>>>,
    baslatma_bolum: gtk::Box,
    steam_dugme: gtk::Button,
    kabuk_dugme: gtk::Button,
    steam_neden: gtk::Label,
    hata_etiket: gtk::Label,
    dil: Dil,
}

impl NasilKullanilirKarti {
    pub fn yeni(
        dil: Dil,
        demo: bool,
        yeniden_bak: Rc<dyn Fn()>,
        kurulum_kopyala: Rc<dyn Fn(&str)>,
        steam_kopyala: Rc<dyn Fn()>,
        kabuk_kopyala: Rc<dyn Fn()>,
    ) -> Self {
        let m = metin(dil);
        let kok = kart_kutusu(None);

        let ust = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let baslik = gtk::Label::new(None);
        baslik.set_text(m.oyun_nasil_baslik);
        baslik.set_xalign(0.0);
        baslik.set_hexpand(true);
        baslik.add_css_class("kart-baslik");

        let yeniden_dugme = gtk::Button::with_label(m.oyun_yeniden_bak);
        yeniden_dugme.set_valign(gtk::Align::Center);
        yeniden_dugme.connect_clicked(move |_| yeniden_bak());

        ust.append(&baslik);
        ust.append(&yeniden_dugme);
        kok.append(&ust);

        let durum_etiket = gtk::Label::new(None);
        durum_etiket.set_text(m.oyun_mh_bilinmiyor);
        durum_etiket.set_xalign(0.0);
        durum_etiket.set_wrap(true);
        kok.append(&durum_etiket);

        // MangoHud kurulu değilse ya da eski sürümdeyse görünen indirme satırı (360 px'te alt satıra akar)
        let kopyalanacak: Rc<Cell<Option<&'static str>>> = Rc::new(Cell::new(None));
        let kurulum_kutu = gtk::Box::new(gtk::Orientation::Vertical, 6);
        kurulum_kutu.set_visible(false);
        let kurulum_akis = gtk::FlowBox::new();
        kurulum_akis.set_selection_mode(gtk::SelectionMode::None);
        kurulum_akis.set_homogeneous(false);
        kurulum_akis.set_column_spacing(8);
        kurulum_akis.set_row_spacing(6);
        kurulum_akis.set_min_children_per_line(1);
        kurulum_akis.set_max_children_per_line(2);

        let kurulum_komut = gtk::Label::new(None);
        kurulum_komut.set_text(MANGOHUD_KURULUM_KOMUTU);
        kurulum_komut.set_xalign(0.0);
        kurulum_komut.set_hexpand(true);
        kurulum_komut.set_selectable(true);
        kurulum_komut.set_wrap(true);
        kurulum_komut.add_css_class("sayisal");

        let kurulum_dugme = gtk::Button::with_label(m.oyun_kurulum_kopyala);
        kurulum_dugme.set_halign(gtk::Align::End);
        {
            let kopya_k = kopyalanacak.clone();
            kurulum_dugme.connect_clicked(move |_| {
                if let Some(adres) = kopya_k.get() {
                    kurulum_kopyala(adres);
                }
            });
        }

        kurulum_akis.insert(&kurulum_komut, -1);
        kurulum_akis.insert(&kurulum_dugme, -1);
        kurulum_kutu.append(&kurulum_akis);

        let kurulum_sonrasi = gtk::Label::new(None);
        kurulum_sonrasi.set_text(m.oyun_kurulum_sonrasi_not);
        kurulum_sonrasi.set_xalign(0.0);
        kurulum_sonrasi.set_wrap(true);
        kurulum_sonrasi.add_css_class("soluk-yazi");
        kurulum_kutu.append(&kurulum_sonrasi);
        kok.append(&kurulum_kutu);

        // Başlatma düğmeleri ve açıklamaları yalnız MangoHud kuruluysa görünür
        let baslatma_bolum = gtk::Box::new(gtk::Orientation::Vertical, 10);
        baslatma_bolum.set_visible(demo);

        // Steam ve uçbirim başlatma kopyalama düğmeleri
        let dugme_akis = gtk::FlowBox::new();
        dugme_akis.set_selection_mode(gtk::SelectionMode::None);
        dugme_akis.set_homogeneous(false);
        dugme_akis.set_column_spacing(10);
        dugme_akis.set_row_spacing(6);
        dugme_akis.set_min_children_per_line(1);
        dugme_akis.set_max_children_per_line(2);

        let steam_dugme = gtk::Button::with_label(m.oyun_steam_kopyala);
        steam_dugme.add_css_class("suggested-action");
        steam_dugme.connect_clicked(move |_| steam_kopyala());

        let kabuk_dugme = gtk::Button::with_label(m.oyun_komut_kopyala);
        kabuk_dugme.connect_clicked(move |_| kabuk_kopyala());

        dugme_akis.insert(&steam_dugme, -1);
        dugme_akis.insert(&kabuk_dugme, -1);
        baslatma_bolum.append(&dugme_akis);

        let steam_neden = gtk::Label::new(None);
        steam_neden.set_xalign(0.0);
        steam_neden.set_wrap(true);
        steam_neden.add_css_class("soluk-yazi");
        steam_neden.set_visible(false);
        baslatma_bolum.append(&steam_neden);

        let hata_etiket = gtk::Label::new(None);
        hata_etiket.set_xalign(0.0);
        hata_etiket.set_wrap(true);
        hata_etiket.add_css_class("durum-kritik");
        hata_etiket.set_visible(false);
        baslatma_bolum.append(&hata_etiket);

        let steam_ipucu = gtk::Label::new(None);
        steam_ipucu.set_text(m.oyun_steam_ipucu);
        steam_ipucu.set_xalign(0.0);
        steam_ipucu.set_wrap(true);
        steam_ipucu.add_css_class("soluk-yazi");
        baslatma_bolum.append(&steam_ipucu);

        let kabuk_ipucu = gtk::Label::new(None);
        kabuk_ipucu.set_text(m.oyun_kabuk_ipucu);
        kabuk_ipucu.set_xalign(0.0);
        kabuk_ipucu.set_wrap(true);
        kabuk_ipucu.add_css_class("soluk-yazi");
        baslatma_bolum.append(&kabuk_ipucu);

        let gecikme_not = gtk::Label::new(None);
        gecikme_not.set_text(&doldur(
            m.oyun_gecikme_ve_shift_not,
            &[("sn", &KAYIT_GECIKME_SN.to_string())],
        ));
        gecikme_not.set_xalign(0.0);
        gecikme_not.set_wrap(true);
        gecikme_not.add_css_class("soluk-yazi");
        baslatma_bolum.append(&gecikme_not);

        kok.append(&baslatma_bolum);

        let kart = Self {
            kok,
            durum_etiket,
            kurulum_kutu,
            kurulum_komut,
            kopyalanacak,
            baslatma_bolum,
            steam_dugme,
            kabuk_dugme,
            steam_neden,
            hata_etiket,
            dil,
        };
        if !demo {
            kart.yol_uygunlugunu_yansit(m);
        }
        kart
    }

    fn yol_uygunlugunu_yansit(&self, m: &'static Metin) {
        let Some(klasor) = oyun_kayit_klasoru() else {
            flow_oge_gorunurlugu(&self.steam_dugme, false);
            flow_oge_gorunurlugu(&self.kabuk_dugme, false);
            self.hata_etiket.set_text(m.oyun_yol_mutlak_degil);
            self.hata_etiket.set_visible(true);
            return;
        };
        match Baslatma::yeni(&klasor, KAYIT_GECIKME_SN) {
            Ok(b) => {
                self.hata_etiket.set_visible(false);
                flow_oge_gorunurlugu(&self.kabuk_dugme, true);
                if b.steam().is_some() {
                    flow_oge_gorunurlugu(&self.steam_dugme, true);
                    self.steam_neden.set_visible(false);
                } else {
                    flow_oge_gorunurlugu(&self.steam_dugme, false);
                    self.steam_neden.set_text(m.oyun_steam_yuzde_neden);
                    self.steam_neden.set_visible(true);
                }
            }
            Err(h) => {
                flow_oge_gorunurlugu(&self.steam_dugme, false);
                flow_oge_gorunurlugu(&self.kabuk_dugme, false);
                self.hata_etiket.set_text(yol_hatasi_metni(h, m));
                self.hata_etiket.set_visible(true);
            }
        }
    }

    pub fn mangohud_guncelle(&self, mh: MangoHud) {
        let m = metin(self.dil);
        self.durum_etiket.set_text(&mangohud_aciklamasi(mh, m));
        let adres = mangohud_kopyalanacak_adres(mh);
        self.kopyalanacak.set(adres);
        if let Some(a) = adres {
            self.kurulum_komut.set_text(a);
        }
        self.kurulum_kutu.set_visible(adres.is_some());
        self.baslatma_bolum.set_visible(!matches!(mh, MangoHud::Yok));
    }

    pub fn hata_goster(&self, hata: Option<&str>) {
        match hata {
            Some(h) => {
                self.hata_etiket.set_text(h);
                self.hata_etiket.set_visible(true);
            }
            None => self.hata_etiket.set_visible(false),
        }
    }
}

pub struct SilKarti {
    pub kok: gtk::Box,
    bilgi_etiket: gtk::Label,
    dugme: gtk::Button,
    dil: Dil,
}

impl SilKarti {
    pub fn yeni(dil: Dil, sil_tiklandi: Rc<dyn Fn()>) -> Self {
        let m = metin(dil);
        let kok = kart_kutusu(Some(m.oyun_sil_baslik));
        kok.set_visible(false);

        let akis = gtk::FlowBox::new();
        akis.set_selection_mode(gtk::SelectionMode::None);
        akis.set_homogeneous(false);
        akis.set_column_spacing(12);
        akis.set_row_spacing(8);
        akis.set_min_children_per_line(1);
        akis.set_max_children_per_line(2);

        let bilgi_etiket = gtk::Label::new(None);
        bilgi_etiket.set_xalign(0.0);
        bilgi_etiket.set_hexpand(true);
        bilgi_etiket.set_wrap(true);
        bilgi_etiket.set_valign(gtk::Align::Center);
        bilgi_etiket.add_css_class("soluk-yazi");

        let dugme = gtk::Button::with_label(m.oyun_sil_dugme);
        dugme.add_css_class("destructive-action");
        dugme.set_halign(gtk::Align::End);
        dugme.connect_clicked(move |_| sil_tiklandi());

        akis.insert(&bilgi_etiket, -1);
        akis.insert(&dugme, -1);
        kok.append(&akis);

        Self {
            kok,
            bilgi_etiket,
            dugme,
            dil,
        }
    }

    pub fn guncelle(&self, ozet: KayitOzeti, siliniyor: bool) {
        if ozet.dosya_sayisi == 0 {
            self.kok.set_visible(false);
            return;
        }
        let m = metin(self.dil);
        self.kok.set_visible(true);
        self.bilgi_etiket.set_text(&doldur(
            m.oyun_sil_bilgi,
            &[
                ("adet", &ozet.dosya_sayisi.to_string()),
                ("boyut", &bayt(ozet.toplam_bayt, self.dil)),
            ],
        ));
        self.dugme.set_sensitive(!siliniyor);
    }
}

/// libadwaita 1.1'de `AdwMessageDialog` olmadığı için `gtk::MessageDialog` ile onay sorar.
pub fn silme_onayi_goster<F: Fn() + 'static>(
    pencere: &adw::ApplicationWindow,
    dosya_sayisi: usize,
    m: &'static Metin,
    onaylandi: F,
) {
    let aciklama = doldur(
        m.oyun_sil_onay_aciklama,
        &[("adet", &dosya_sayisi.to_string())],
    );
    let dialog = gtk::MessageDialog::builder()
        .transient_for(pencere)
        .modal(true)
        .message_type(gtk::MessageType::Warning)
        .buttons(gtk::ButtonsType::None)
        .use_markup(false)
        .text(m.oyun_sil_onay_baslik)
        .secondary_text(&aciklama)
        .build();

    dialog.add_button(m.islem_vazgec, gtk::ResponseType::Cancel);
    let sil_dugme = dialog.add_button(m.oyun_sil_dugme, gtk::ResponseType::Accept);
    sil_dugme.add_css_class("destructive-action");
    dialog.set_default_response(gtk::ResponseType::Cancel);

    dialog.connect_response(move |d, yanit| {
        d.close();
        if yanit == gtk::ResponseType::Accept {
            onaylandi();
        }
    });

    dialog.present();
}

fn saat_bicimle(zaman_ms: u64) -> Option<String> {
    let dt = glib::DateTime::from_unix_local((zaman_ms / 1000) as i64).ok()?;
    Some(format!("{:02}:{:02}:{:02}", dt.hour(), dt.minute(), dt.second()))
}

#[cfg(test)]
mod testler {
    use super::*;
    use oyun::yonerge::{Surum, RELEASES};

    #[test]
    fn mangohud_kopyalanacak_adres_durumlara_gore_secilir() {
        assert_eq!(mangohud_kopyalanacak_adres(MangoHud::Yok), Some(RELEASES));
        assert_eq!(
            mangohud_kopyalanacak_adres(MangoHud::CanliYok(Surum(0, 6, 5))),
            Some(RELEASES)
        );
        assert_eq!(
            mangohud_kopyalanacak_adres(MangoHud::SurumBilinmiyor),
            None
        );
        assert_eq!(
            mangohud_kopyalanacak_adres(MangoHud::Uygun(Surum(0, 8, 1))),
            None
        );
    }
}
