//! Robotik sayfası 2. bölüm: izlenen topic kartları (en çok 8).
//!
//! Her kartta büyük Hz, beklenen hız (düşüş varsa), sapma, mesaj yaşı / `YasDurumu`
//! uyarısı, veri miktarı, "Beklenen hızdan düşük" rozeti, geçmiş düşüşler tek satır,
//! zaman eksenli Hz ve yaş grafikleri (`grafik::zaman_grafik_ciz`), komut kopyala
//! ve "Bırak" düğmesi bulunur.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gtk::{glib, pango};

use ortak::metin::{doldur, metin, Dil};
use robotik::sozlesme::{OlcumDurumu, YasDurumu};
use robotik::{Izlenen, Nokta};

use crate::bicim::hiz;
use crate::grafik::{zaman_grafik_ciz, ZamanGrafikAyar, ZamanSerisi};
use crate::kara_kutu::ZamanNoktasi;
use crate::renk::{durum_sinifi_uygula, Durum, RenkPaleti};
use crate::robotik_durum::{
    beklenen_hiz_metni, hz_bicimle, ms_bicimle, noktalardan_zaman_parcalari, olcum_durumu_metni,
    red_nedeni_metni, topic_hz_komutu, yas_durumu_metni,
};
use crate::sayfalar::{flow_oge_gorunurlugu, kart_kutusu, CizimBaglami, MetrikBlok};

#[derive(Default)]
struct GrafikVeri {
    bas_ms: u64,
    son_ms: u64,
    hz_parcalar: Vec<Vec<ZamanNoktasi>>,
    yas_parcalar: Vec<Vec<ZamanNoktasi>>,
    hz_tavan: f64,
    yas_tavan: f64,
}

struct IzlenenKart {
    topic_adi: String,
    dusuk_rozet: gtk::Label,
    kopyala_dugme: gtk::Button,
    durum_not: gtk::Label,
    buyuk_hz: gtk::Label,
    beklenen_etiket: gtk::Label,
    sapma_blok: MetrikBlok,
    yas_blok: MetrikBlok,
    veri_blok: MetrikBlok,
    dusus_gecmis_etiket: gtk::Label,
    hz_grafik: gtk::DrawingArea,
    yas_grafik_kutu: gtk::Box,
    yas_grafik: gtk::DrawingArea,
    yas_neden_etiket: gtk::Label,
    grafik_veri: Rc<RefCell<GrafikVeri>>,
    komut_tutucu: Rc<RefCell<Option<String>>>,
}

pub struct IzlenenlerBolumu {
    pub kok: gtk::Box,
    bos_etiket: gtk::Label,
    kartlar_kutu: gtk::Box,
    kartlar: Vec<IzlenenKart>,
    baglam: CizimBaglami,
    birak_cb: Rc<dyn Fn(&str)>,
    kopyala_cb: Rc<dyn Fn(&str)>,
}

impl IzlenenlerBolumu {
    pub fn yeni(
        baglam: CizimBaglami,
        birak_cb: Rc<dyn Fn(&str)>,
        kopyala_cb: Rc<dyn Fn(&str)>,
    ) -> Self {
        let m = metin(baglam.dil);
        let kok = gtk::Box::new(gtk::Orientation::Vertical, 10);

        let baslik = gtk::Label::new(None);
        baslik.set_text(m.robotik_izlenen_baslik);
        baslik.set_xalign(0.0);
        baslik.add_css_class("bolum-baslik");
        kok.append(&baslik);

        let bos_kart = kart_kutusu(None);
        let bos_etiket = gtk::Label::new(None);
        bos_etiket.set_text(m.robotik_izlenen_bos);
        bos_etiket.set_xalign(0.0);
        bos_etiket.set_wrap(true);
        bos_etiket.add_css_class("soluk-yazi");
        bos_kart.append(&bos_etiket);
        kok.append(&bos_kart);

        let kartlar_kutu = gtk::Box::new(gtk::Orientation::Vertical, 12);
        kartlar_kutu.set_visible(false);
        kok.append(&kartlar_kutu);

        Self {
            kok,
            bos_etiket,
            kartlar_kutu,
            kartlar: Vec::new(),
            baglam,
            birak_cb,
            kopyala_cb,
        }
    }

    pub fn guncelle(&mut self, izlenenler: &[Izlenen], ros1: bool) {
        let bos = izlenenler.is_empty();
        if let Some(ebeveyn) = self.bos_etiket.parent() {
            ebeveyn.set_visible(bos);
        }
        self.kartlar_kutu.set_visible(!bos);

        if bos {
            if !self.kartlar.is_empty() {
                while let Some(c) = self.kartlar_kutu.first_child() {
                    self.kartlar_kutu.remove(&c);
                }
                self.kartlar.clear();
            }
            return;
        }

        let degisti = izlenenler.len() != self.kartlar.len()
            || !izlenenler
                .iter()
                .zip(&self.kartlar)
                .all(|(i, k)| i.topic == k.topic_adi);
        if degisti {
            while let Some(c) = self.kartlar_kutu.first_child() {
                self.kartlar_kutu.remove(&c);
            }
            self.kartlar.clear();
            for iz in izlenenler {
                let (kutu, kart) = izlenen_karti_kur(
                    &iz.topic,
                    &self.baglam,
                    self.birak_cb.clone(),
                    self.kopyala_cb.clone(),
                );
                self.kartlar_kutu.append(&kutu);
                self.kartlar.push(kart);
            }
        }

        for (kart, iz) in self.kartlar.iter().zip(izlenenler) {
            izlenen_karti_guncelle(kart, iz, ros1, self.baglam.dil);
        }
    }

    pub fn ciz(&self) {
        for kart in &self.kartlar {
            kart.hz_grafik.queue_draw();
            if kart.yas_grafik_kutu.is_visible() {
                kart.yas_grafik.queue_draw();
            }
        }
    }
}

fn izlenen_karti_kur(
    topic_adi: &str,
    baglam: &CizimBaglami,
    birak_cb: Rc<dyn Fn(&str)>,
    kopyala_cb: Rc<dyn Fn(&str)>,
) -> (gtk::Box, IzlenenKart) {
    let dil = baglam.dil;
    let m = metin(dil);
    let kart = kart_kutusu(None);

    // Üst başlık: solda topic adı + düşük rozeti, sağ kenarda kopyala ve Bırak düğmeleri
    let ust = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    ust.set_valign(gtk::Align::Center);

    let sol = gtk::Box::new(gtk::Orientation::Vertical, 4);
    sol.set_hexpand(true);

    let ad_etiket = gtk::Label::new(None);
    ad_etiket.set_text(topic_adi);
    ad_etiket.set_xalign(0.0);
    ad_etiket.set_hexpand(true);
    ad_etiket.set_ellipsize(pango::EllipsizeMode::End);
    ad_etiket.add_css_class("kenar-baslik");
    ad_etiket.set_valign(gtk::Align::Center);

    let dusuk_rozet = gtk::Label::new(None);
    dusuk_rozet.set_text(m.robotik_dusuk_rozet);
    dusuk_rozet.set_halign(gtk::Align::Start);
    dusuk_rozet.set_hexpand(false);
    dusuk_rozet.add_css_class("durum-rozet");
    durum_sinifi_uygula(&dusuk_rozet, Durum::Uyari);
    dusuk_rozet.set_visible(false);

    sol.append(&ad_etiket);
    sol.append(&dusuk_rozet);

    let dugmeler = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    dugmeler.set_halign(gtk::Align::End);
    dugmeler.set_valign(gtk::Align::Center);

    let komut_tutucu: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
    let kopyala_dugme = gtk::Button::from_icon_name("edit-copy-symbolic");
    kopyala_dugme.set_tooltip_text(Some(m.robotik_komut_kopyala));
    kopyala_dugme.add_css_class("flat");
    {
        let tut = komut_tutucu.clone();
        kopyala_dugme.connect_clicked(move |_| {
            let komut = tut.try_borrow().ok().and_then(|k| k.clone());
            if let Some(k) = komut {
                kopyala_cb(&k);
            }
        });
    }

    let birak_dugme = gtk::Button::with_label(m.robotik_birak_dugme);
    {
        let t_ad = topic_adi.to_owned();
        birak_dugme.connect_clicked(move |_| {
            birak_cb(&t_ad);
        });
    }

    dugmeler.append(&kopyala_dugme);
    dugmeler.append(&birak_dugme);

    ust.append(&sol);
    ust.append(&dugmeler);
    kart.append(&ust);

    let durum_not = gtk::Label::new(None);
    durum_not.set_xalign(0.0);
    durum_not.set_wrap(true);
    durum_not.add_css_class("soluk-yazi");
    durum_not.set_visible(false);
    kart.append(&durum_not);

    // Ana hız + yardımcı metrikler
    let metrik_akis = gtk::FlowBox::new();
    metrik_akis.set_selection_mode(gtk::SelectionMode::None);
    metrik_akis.set_homogeneous(false);
    metrik_akis.set_column_spacing(18);
    metrik_akis.set_row_spacing(6);
    metrik_akis.set_min_children_per_line(1);
    metrik_akis.set_max_children_per_line(4);

    let hz_kutu = gtk::Box::new(gtk::Orientation::Vertical, 2);
    let buyuk_hz = gtk::Label::new(None);
    buyuk_hz.set_text("—");
    buyuk_hz.set_xalign(0.0);
    buyuk_hz.add_css_class("buyuk-yuzde");

    let beklenen_etiket = gtk::Label::new(None);
    beklenen_etiket.set_xalign(0.0);
    beklenen_etiket.add_css_class("soluk-yazi");
    beklenen_etiket.add_css_class("sayisal");
    beklenen_etiket.set_visible(false);

    hz_kutu.append(&buyuk_hz);
    hz_kutu.append(&beklenen_etiket);

    let sapma_blok = MetrikBlok::yeni(m.robotik_sapma_baslik);
    let yas_blok = MetrikBlok::yeni(m.robotik_yas_baslik);
    let veri_blok = MetrikBlok::yeni(m.robotik_veri_baslik);

    metrik_akis.insert(&hz_kutu, -1);
    metrik_akis.insert(&sapma_blok.kutu, -1);
    metrik_akis.insert(&yas_blok.kutu, -1);
    metrik_akis.insert(&veri_blok.kutu, -1);
    kart.append(&metrik_akis);

    // Geçmiş düşüşler tek satırda
    let dusus_gecmis_etiket = gtk::Label::new(None);
    dusus_gecmis_etiket.set_xalign(0.0);
    dusus_gecmis_etiket.set_wrap(true);
    dusus_gecmis_etiket.add_css_class("soluk-yazi");
    dusus_gecmis_etiket.set_visible(false);
    kart.append(&dusus_gecmis_etiket);

    let grafik_veri = Rc::new(RefCell::new(GrafikVeri::default()));

    // Hız grafiği
    let hz_baslik = gtk::Label::new(None);
    hz_baslik.set_text(m.robotik_grafik_hiz);
    hz_baslik.set_xalign(0.0);
    hz_baslik.add_css_class("soluk-yazi");
    kart.append(&hz_baslik);

    let hz_grafik = gtk::DrawingArea::new();
    hz_grafik.set_content_height(105);
    hz_grafik.set_hexpand(true);
    {
        let b = baglam.clone();
        let gv = grafik_veri.clone();
        hz_grafik.set_draw_func(move |_alan, cr, w, h| {
            let p = RenkPaleti::al(b.palet.get(), b.koyu.get());
            let Ok(v) = gv.try_borrow() else {
                return;
            };
            let tavan = v.hz_tavan.max(1.0);
            let etiket = format!("{} Hz", hz_bicimle(tavan, b.dil));
            let ayar = ZamanGrafikAyar {
                bas_ms: v.bas_ms,
                son_ms: v.son_ms.max(v.bas_ms.saturating_add(1)),
                tavan: Some(tavan),
                min_tavan: 1.0,
                tavan_etiketi: Some(etiket),
                secilen_ms: None,
            };
            let seri = [ZamanSerisi {
                parcalar: &v.hz_parcalar,
                renk: p.cpu,
                tepe_goster: false,
            }];
            zaman_grafik_ciz(cr, w, h, &seri, &ayar, &p);
        });
    }
    kart.append(&hz_grafik);

    // Mesaj yaşı grafiği (yaş hiç yoksa gizlenir, yerine nedeni gösterilir)
    let yas_grafik_kutu = gtk::Box::new(gtk::Orientation::Vertical, 4);
    let yas_baslik = gtk::Label::new(None);
    yas_baslik.set_text(m.robotik_grafik_yas);
    yas_baslik.set_xalign(0.0);
    yas_baslik.add_css_class("soluk-yazi");
    yas_grafik_kutu.append(&yas_baslik);

    let yas_grafik = gtk::DrawingArea::new();
    yas_grafik.set_content_height(90);
    yas_grafik.set_hexpand(true);
    {
        let b = baglam.clone();
        let gv = grafik_veri.clone();
        yas_grafik.set_draw_func(move |_alan, cr, w, h| {
            let p = RenkPaleti::al(b.palet.get(), b.koyu.get());
            let Ok(v) = gv.try_borrow() else {
                return;
            };
            let tavan = v.yas_tavan.max(10.0);
            let ayar = ZamanGrafikAyar {
                bas_ms: v.bas_ms,
                son_ms: v.son_ms.max(v.bas_ms.saturating_add(1)),
                tavan: Some(tavan),
                min_tavan: 10.0,
                tavan_etiketi: Some(ms_bicimle(tavan, b.dil)),
                secilen_ms: None,
            };
            let seri = [ZamanSerisi {
                parcalar: &v.yas_parcalar,
                renk: p.sicaklik,
                tepe_goster: false,
            }];
            zaman_grafik_ciz(cr, w, h, &seri, &ayar, &p);
        });
    }
    yas_grafik_kutu.append(&yas_grafik);
    yas_grafik_kutu.set_visible(false);
    kart.append(&yas_grafik_kutu);

    let yas_neden_etiket = gtk::Label::new(None);
    yas_neden_etiket.set_xalign(0.0);
    yas_neden_etiket.set_wrap(true);
    yas_neden_etiket.add_css_class("soluk-yazi");
    yas_neden_etiket.set_visible(false);
    kart.append(&yas_neden_etiket);

    (
        kart,
        IzlenenKart {
            topic_adi: topic_adi.to_owned(),
            dusuk_rozet,
            kopyala_dugme,
            durum_not,
            buyuk_hz,
            beklenen_etiket,
            sapma_blok,
            yas_blok,
            veri_blok,
            dusus_gecmis_etiket,
            hz_grafik,
            yas_grafik_kutu,
            yas_grafik,
            yas_neden_etiket,
            grafik_veri,
            komut_tutucu,
        },
    )
}

fn izlenen_karti_guncelle(kart: &IzlenenKart, iz: &Izlenen, ros1: bool, dil: Dil) {
    let m = metin(dil);
    let komut = topic_hz_komutu(&iz.topic, ros1);
    kart.kopyala_dugme.set_visible(komut.is_some());
    if let Ok(mut tut) = kart.komut_tutucu.try_borrow_mut() {
        *tut = komut;
    }

    let aktif_dusus = iz.dususler.last().filter(|d| d.suruyor);
    kart.dusuk_rozet.set_visible(aktif_dusus.is_some());

    // Red veya ölçüm durumu notu
    if let Some(red) = iz.red {
        kart.durum_not.set_text(red_nedeni_metni(red, m));
        kart.durum_not.set_visible(true);
    } else if let Some(ref o) = iz.olcum {
        if o.durum != OlcumDurumu::Olculuyor {
            kart.durum_not.set_text(olcum_durumu_metni(o.durum, m));
            kart.durum_not.set_visible(true);
        } else {
            kart.durum_not.set_visible(false);
        }
    } else {
        kart.durum_not.set_visible(false);
    }

    // Hız, sapma, yaş, veri miktarı
    let saat_uyumsuz = iz
        .olcum
        .as_ref()
        .and_then(|o| o.yas_durumu)
        == Some(YasDurumu::SaatUyumsuz);

    if let Some(ref o) = iz.olcum {
        match o.hz.filter(|h| h.is_finite() && *h >= 0.0) {
            Some(hz) if o.durum == OlcumDurumu::Olculuyor => {
                kart.buyuk_hz.set_text(&format!("{} Hz", hz_bicimle(hz, dil)));
            }
            _ => kart.buyuk_hz.set_text("—"),
        }

        match o.sapma_ms.filter(|s| s.is_finite() && *s >= 0.0) {
            Some(s) => {
                kart.sapma_blok.deger.set_text(&ms_bicimle(s, dil));
                flow_oge_gorunurlugu(&kart.sapma_blok.kutu, true);
            }
            None => flow_oge_gorunurlugu(&kart.sapma_blok.kutu, false),
        }

        // SaatUyumsuz ise yaş değeri asla gösterilmez; güvenilir olmadığı söylenir.
        if saat_uyumsuz {
            flow_oge_gorunurlugu(&kart.yas_blok.kutu, false);
        } else {
            match o.yas_ms.filter(|y| y.is_finite() && *y >= 0.0) {
                Some(y) => {
                    kart.yas_blok.deger.set_text(&ms_bicimle(y, dil));
                    flow_oge_gorunurlugu(&kart.yas_blok.kutu, true);
                }
                None => flow_oge_gorunurlugu(&kart.yas_blok.kutu, false),
            }
        }

        match o.bayt_sn.filter(|b| b.is_finite() && *b >= 0.0) {
            Some(b) => {
                kart.veri_blok.deger.set_text(&hiz(b as u64, dil));
                flow_oge_gorunurlugu(&kart.veri_blok.kutu, true);
            }
            None => flow_oge_gorunurlugu(&kart.veri_blok.kutu, false),
        }
    } else {
        kart.buyuk_hz.set_text("—");
        flow_oge_gorunurlugu(&kart.sapma_blok.kutu, false);
        flow_oge_gorunurlugu(&kart.yas_blok.kutu, false);
        flow_oge_gorunurlugu(&kart.veri_blok.kutu, false);
    }

    // Beklenen / alışılmış hız (kullanıcı ayarı ile ölçülerek öğrenilen ayrılır)
    if let Some(beklenen) = iz.beklenen {
        kart.beklenen_etiket
            .set_text(&beklenen_hiz_metni(beklenen, dil, m));
        kart.beklenen_etiket.set_visible(true);
    } else {
        kart.beklenen_etiket.set_visible(false);
    }

    // Geçmiş düşüşler tek satır
    if iz.dususler.is_empty() {
        kart.dusus_gecmis_etiket.set_visible(false);
    } else {
        let son_ms = iz.dususler.last().map(|d| d.baslangic_ms).unwrap_or(0);
        let saat = saat_dakika_saniye(son_ms);
        let yazi = if iz.dususler.len() == 1 {
            doldur(m.robotik_dusus_gecmis_tek, &[("saat", &saat)])
        } else {
            doldur(
                m.robotik_dusus_gecmis_cok,
                &[
                    ("adet", &iz.dususler.len().to_string()),
                    ("saat", &saat),
                ],
            )
        };
        kart.dusus_gecmis_etiket.set_text(&yazi);
        kart.dusus_gecmis_etiket.set_visible(true);
    }

    // Grafikler
    let noktalar: Vec<Nokta> = iz.gecmis.noktalar().copied().collect();
    let hz_parcalar = noktalardan_zaman_parcalari(&noktalar, |n| n.hz);
    let yas_parcalar = if saat_uyumsuz {
        Vec::new()
    } else {
        noktalardan_zaman_parcalari(&noktalar, |n| n.yas_ms)
    };
    let bas_ms = noktalar.first().map(|n| n.zaman_ms).unwrap_or(0);
    let son_ms = noktalar.last().map(|n| n.zaman_ms).unwrap_or(bas_ms);
    let hz_tavan = parca_en_buyuk(&hz_parcalar, 1.0) * 1.15;
    let yas_tavan = parca_en_buyuk(&yas_parcalar, 10.0) * 1.15;
    let yas_veri_var = !yas_parcalar.is_empty();

    if let Ok(mut gv) = kart.grafik_veri.try_borrow_mut() {
        gv.bas_ms = bas_ms;
        gv.son_ms = son_ms;
        gv.hz_parcalar = hz_parcalar;
        gv.yas_parcalar = yas_parcalar;
        gv.hz_tavan = hz_tavan;
        gv.yas_tavan = yas_tavan;
    }

    kart.hz_grafik.queue_draw();

    if yas_veri_var {
        kart.yas_grafik_kutu.set_visible(true);
        kart.yas_grafik.queue_draw();
        if let Some(yd) = iz
            .olcum
            .as_ref()
            .and_then(|o| o.yas_durumu)
            .filter(|y| *y != YasDurumu::Tamam)
        {
            kart.yas_neden_etiket.set_text(yas_durumu_metni(yd, m));
            kart.yas_neden_etiket.set_visible(true);
        } else {
            kart.yas_neden_etiket.set_visible(false);
        }
    } else {
        kart.yas_grafik_kutu.set_visible(false);
        let neden = iz
            .olcum
            .as_ref()
            .and_then(|o| o.yas_durumu)
            .filter(|y| *y != YasDurumu::Tamam)
            .map(|y| yas_durumu_metni(y, m))
            .unwrap_or(m.robotik_yas_yok_not);
        kart.yas_neden_etiket.set_text(neden);
        kart.yas_neden_etiket.set_visible(true);
    }
}

fn parca_en_buyuk(parcalar: &[Vec<ZamanNoktasi>], taban: f64) -> f64 {
    let mut en = taban;
    for p in parcalar {
        for n in p {
            if n.tepe.is_finite() && n.tepe > en {
                en = n.tepe;
            }
        }
    }
    en
}

pub(crate) fn saat_dakika_saniye(zaman_ms: u64) -> String {
    let sn = (zaman_ms / 1000) as i64;
    match glib::DateTime::from_unix_local(sn) {
        Ok(dt) => format!("{:02}:{:02}:{:02}", dt.hour(), dt.minute(), dt.second()),
        Err(_) => "—".to_owned(),
    }
}
