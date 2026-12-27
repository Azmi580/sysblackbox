//! Robotik sayfası 3. ve 4. bölümler: Topic listesi ve Node listesi (kaybolanlar üstte).
//!
//! Büyük listelerde (yüzlerce node/topic) satır bileşenleri havuzda yeniden kullanılır;
//! her saniye widget ağacı yıkılıp kurulmaz, arama ve kaydırma konumu korunur.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use adw::prelude::*;
use gtk::pango;

use ortak::metin::{doldur, metin, Dil};
use robotik::sozlesme::{Dugum, DugumDurumu, Kaybolan, Kesinlik, Makine, SurecDurumu, Topic};

use crate::bicim::{bayt, yuzde_ondalik};
use crate::renk::{durum_sinifi_uygula, Durum};
use crate::robotik_durum::{
    gorunur_kaybolanlar, izleme_siniri_dolu_mu, node_bilgi_komutu, surec_kaynak_esle,
    topic_hz_komutu, SurecKaynak,
};
use crate::sayfalar::{flow_oge_gorunurlugu, kart_kutusu};
use crate::sayfalar::robotik::izlenenler::saat_dakika_saniye;

struct TopicSatir {
    kutu: gtk::Box,
    ad: gtk::Label,
    tur: gtk::Label,
    sayac: gtk::Label,
    qos_rozet: gtk::Label,
    kopyala_dugme: gtk::Button,
    izle_dugme: gtk::Button,
    guncel_ad: Rc<RefCell<String>>,
    izleniyor_bayrak: Rc<Cell<bool>>,
    guncel_komut: Rc<RefCell<Option<String>>>,
}

pub struct TopicListesiKarti {
    pub kok: gtk::Box,
    arama: gtk::SearchEntry,
    gizliler_kutu: gtk::CheckButton,
    sinir_not: gtk::Label,
    alinmayan_not: gtk::Label,
    bos_etiket: gtk::Label,
    liste_kutu: gtk::Box,
    havuz: Vec<TopicSatir>,
    dil: Dil,
    izle_cb: Rc<dyn Fn(&str)>,
    birak_cb: Rc<dyn Fn(&str)>,
    kopyala_cb: Rc<dyn Fn(&str)>,
}

impl TopicListesiKarti {
    pub fn yeni(
        dil: Dil,
        filtre_degisti: Rc<dyn Fn()>,
        izle_cb: Rc<dyn Fn(&str)>,
        birak_cb: Rc<dyn Fn(&str)>,
        kopyala_cb: Rc<dyn Fn(&str)>,
    ) -> Self {
        let m = metin(dil);
        let kok = kart_kutusu(Some(m.robotik_topicler_baslik));

        let abone_not = gtk::Label::new(None);
        abone_not.set_text(m.robotik_topic_abone_notu);
        abone_not.set_xalign(0.0);
        abone_not.set_wrap(true);
        abone_not.add_css_class("soluk-yazi");
        kok.append(&abone_not);

        let ust = gtk::FlowBox::new();
        ust.set_selection_mode(gtk::SelectionMode::None);
        ust.set_homogeneous(false);
        ust.set_column_spacing(12);
        ust.set_row_spacing(6);
        ust.set_min_children_per_line(1);
        ust.set_max_children_per_line(2);

        let arama = gtk::SearchEntry::new();
        arama.set_placeholder_text(Some(m.robotik_topic_arama_ipucu));
        arama.set_hexpand(true);
        arama.set_width_chars(10);

        let gizliler_kutu = gtk::CheckButton::with_label(m.robotik_gizlileri_goster);
        gizliler_kutu.set_active(false);
        gizliler_kutu.set_valign(gtk::Align::Center);

        ust.insert(&arama, -1);
        ust.insert(&gizliler_kutu, -1);
        kok.append(&ust);

        {
            let cb = filtre_degisti.clone();
            arama.connect_search_changed(move |_| cb());
        }
        {
            let cb = filtre_degisti;
            gizliler_kutu.connect_toggled(move |_| cb());
        }

        let sinir_not = gtk::Label::new(None);
        sinir_not.set_text(m.robotik_sinir_dolu_ipucu);
        sinir_not.set_xalign(0.0);
        sinir_not.set_wrap(true);
        sinir_not.add_css_class("soluk-yazi");
        sinir_not.set_visible(false);
        kok.append(&sinir_not);

        let alinmayan_not = gtk::Label::new(None);
        alinmayan_not.set_xalign(0.0);
        alinmayan_not.set_wrap(true);
        alinmayan_not.add_css_class("soluk-yazi");
        alinmayan_not.set_visible(false);
        kok.append(&alinmayan_not);

        let bos_etiket = gtk::Label::new(None);
        bos_etiket.set_text(m.robotik_topic_bos);
        bos_etiket.set_xalign(0.0);
        bos_etiket.add_css_class("soluk-yazi");
        bos_etiket.set_visible(false);
        kok.append(&bos_etiket);

        let liste_kutu = gtk::Box::new(gtk::Orientation::Vertical, 8);
        kok.append(&liste_kutu);

        Self {
            kok,
            arama,
            gizliler_kutu,
            sinir_not,
            alinmayan_not,
            bos_etiket,
            liste_kutu,
            havuz: Vec::new(),
            dil,
            izle_cb,
            birak_cb,
            kopyala_cb,
        }
    }

    pub fn gizliler_acik(&self) -> bool {
        self.gizliler_kutu.is_active()
    }

    pub fn guncelle(
        &mut self,
        topicler: &[Topic],
        alinmayan: u64,
        izlenen_kume: &HashSet<&str>,
        izlenen_sayisi: usize,
        ros1: bool,
    ) {
        let m = metin(self.dil);
        let sinir_dolu = izleme_siniri_dolu_mu(izlenen_sayisi);
        self.sinir_not.set_visible(sinir_dolu);

        if alinmayan > 0 {
            self.alinmayan_not
                .set_text(&doldur(m.robotik_alinmayan_not, &[("adet", &alinmayan.to_string())]));
            self.alinmayan_not.set_visible(true);
        } else {
            self.alinmayan_not.set_visible(false);
        }

        let aranan = self.arama.text().trim().to_lowercase();
        let gizli_goster = self.gizliler_kutu.is_active();

        let gorunurler: Vec<&Topic> = topicler
            .iter()
            .filter(|t| gizli_goster || !t.gizli)
            .filter(|t| {
                if aranan.is_empty() {
                    return true;
                }
                t.ad.to_lowercase().contains(&aranan)
                    || t.tipler.iter().any(|tp| tp.to_lowercase().contains(&aranan))
            })
            .collect();

        self.bos_etiket.set_visible(gorunurler.is_empty());

        while self.havuz.len() < gorunurler.len() {
            let satir = topic_satiri_kur(
                self.dil,
                self.izle_cb.clone(),
                self.birak_cb.clone(),
                self.kopyala_cb.clone(),
            );
            self.liste_kutu.append(&satir.kutu);
            self.havuz.push(satir);
        }

        for (i, satir) in self.havuz.iter().enumerate() {
            let Some(topic) = gorunurler.get(i) else {
                satir.kutu.set_visible(false);
                continue;
            };
            satir.kutu.set_visible(true);
            satir.ad.set_text(&topic.ad);

            if topic.tipler.is_empty() {
                satir.tur.set_visible(false);
            } else {
                satir.tur.set_text(&topic.tipler.join(", "));
                satir.tur.set_visible(true);
            }

            satir.sayac.set_text(&doldur(
                m.robotik_topic_yayinci_abone,
                &[
                    ("yayinci", &topic.yayinci_sayisi.to_string()),
                    ("abone", &topic.abone_sayisi.to_string()),
                ],
            ));
            flow_oge_gorunurlugu(&satir.qos_rozet, topic.qos_uyumsuz);

            let komut = topic_hz_komutu(&topic.ad, ros1);
            satir.kopyala_dugme.set_visible(komut.is_some());
            if let Ok(mut k) = satir.guncel_komut.try_borrow_mut() {
                *k = komut;
            }
            if let Ok(mut ad) = satir.guncel_ad.try_borrow_mut() {
                if *ad != topic.ad {
                    ad.clear();
                    ad.push_str(&topic.ad);
                }
            }

            let izleniyor = izlenen_kume.contains(topic.ad.as_str()) || topic.izleniyor;
            satir.izleniyor_bayrak.set(izleniyor);
            if izleniyor {
                satir.izle_dugme.set_label(m.robotik_izleniyor_dugme);
                satir.izle_dugme.set_sensitive(true);
                satir.izle_dugme.set_tooltip_text(Some(m.robotik_birak_dugme));
            } else {
                satir.izle_dugme.set_label(m.robotik_izle_dugme);
                satir.izle_dugme.set_sensitive(!sinir_dolu);
                satir
                    .izle_dugme
                    .set_tooltip_text(if sinir_dolu {
                        Some(m.robotik_sinir_dolu_ipucu)
                    } else {
                        None
                    });
            }
        }
    }
}

fn topic_satiri_kur(
    dil: Dil,
    izle_cb: Rc<dyn Fn(&str)>,
    birak_cb: Rc<dyn Fn(&str)>,
    kopyala_cb: Rc<dyn Fn(&str)>,
) -> TopicSatir {
    let m = metin(dil);
    let kutu = gtk::Box::new(gtk::Orientation::Vertical, 4);
    kutu.add_css_class("neden-satir");

    let ust = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let metin_kutu = gtk::Box::new(gtk::Orientation::Vertical, 2);
    metin_kutu.set_hexpand(true);

    let ad = gtk::Label::new(None);
    ad.set_xalign(0.0);
    ad.set_ellipsize(pango::EllipsizeMode::End);
    ad.add_css_class("kenar-baslik");

    let tur = gtk::Label::new(None);
    tur.set_xalign(0.0);
    tur.set_ellipsize(pango::EllipsizeMode::End);
    tur.add_css_class("soluk-yazi");

    let alt_bilgi = gtk::FlowBox::new();
    alt_bilgi.set_selection_mode(gtk::SelectionMode::None);
    alt_bilgi.set_homogeneous(false);
    alt_bilgi.set_column_spacing(8);
    alt_bilgi.set_row_spacing(4);
    alt_bilgi.set_min_children_per_line(1);
    alt_bilgi.set_max_children_per_line(2);

    let sayac = gtk::Label::new(None);
    sayac.set_xalign(0.0);
    sayac.add_css_class("soluk-yazi");
    sayac.add_css_class("sayisal");

    let qos_rozet = gtk::Label::new(None);
    qos_rozet.set_text(m.robotik_topic_qos_uyari);
    qos_rozet.set_halign(gtk::Align::Start);
    qos_rozet.set_hexpand(false);
    qos_rozet.add_css_class("durum-rozet");
    durum_sinifi_uygula(&qos_rozet, Durum::Uyari);

    alt_bilgi.insert(&sayac, -1);
    alt_bilgi.insert(&qos_rozet, -1);
    flow_oge_gorunurlugu(&qos_rozet, false);

    metin_kutu.append(&ad);
    metin_kutu.append(&tur);
    metin_kutu.append(&alt_bilgi);

    let dugmeler = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    dugmeler.set_valign(gtk::Align::Center);

    let guncel_komut: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
    let kopyala_dugme = gtk::Button::from_icon_name("edit-copy-symbolic");
    kopyala_dugme.set_tooltip_text(Some(m.robotik_komut_kopyala));
    kopyala_dugme.add_css_class("flat");
    {
        let k_tut = guncel_komut.clone();
        kopyala_dugme.connect_clicked(move |_| {
            let komut = k_tut.try_borrow().ok().and_then(|k| k.clone());
            if let Some(k) = komut {
                kopyala_cb(&k);
            }
        });
    }

    let guncel_ad: Rc<RefCell<String>> = Rc::new(RefCell::new(String::new()));
    let izleniyor_bayrak = Rc::new(Cell::new(false));
    let izle_dugme = gtk::Button::with_label(m.robotik_izle_dugme);
    {
        let ad_k = guncel_ad.clone();
        let bayrak = izleniyor_bayrak.clone();
        izle_dugme.connect_clicked(move |_| {
            let ad_s = ad_k.try_borrow().ok().map(|s| s.clone());
            if let Some(a) = ad_s.filter(|s| !s.is_empty()) {
                if bayrak.get() {
                    birak_cb(&a);
                } else {
                    izle_cb(&a);
                }
            }
        });
    }

    dugmeler.append(&kopyala_dugme);
    dugmeler.append(&izle_dugme);

    ust.append(&metin_kutu);
    ust.append(&dugmeler);
    kutu.append(&ust);

    TopicSatir {
        kutu,
        ad,
        tur,
        sayac,
        qos_rozet,
        kopyala_dugme,
        izle_dugme,
        guncel_ad,
        izleniyor_bayrak,
        guncel_komut,
    }
}

struct KaybolanSatir {
    kutu: gtk::Box,
    ad: gtk::Label,
    saat: gtk::Label,
}

struct NodeSatir {
    acilir: gtk::Expander,
    ad: gtk::Label,
    kaynak: gtk::Label,
    uyari_rozet: gtk::Label,
    kopyala_dugme: gtk::Button,
    yayin_etiket: gtk::Label,
    abone_etiket: gtk::Label,
    guncel_ad: Rc<RefCell<String>>,
    guncel_komut: Rc<RefCell<Option<String>>>,
}

/// İzlenen topic'lerden hemen sonra duran, süzülmüş kaybolan node'lar kutusu.
pub struct KaybolanlarKarti {
    pub kok: gtk::Box,
    baslik: gtk::Label,
    liste: gtk::Box,
    havuz: Vec<KaybolanSatir>,
    dil: Dil,
}

impl KaybolanlarKarti {
    pub fn yeni(dil: Dil) -> Self {
        let m = metin(dil);
        let kok = gtk::Box::new(gtk::Orientation::Vertical, 6);
        kok.add_css_class("kisitlama-kutu");
        kok.set_visible(false);

        let baslik = gtk::Label::new(None);
        baslik.set_text(m.robotik_kaybolanlar_baslik);
        baslik.set_xalign(0.0);
        baslik.add_css_class("kart-baslik");
        let liste = gtk::Box::new(gtk::Orientation::Vertical, 4);

        kok.append(&baslik);
        kok.append(&liste);

        Self {
            kok,
            baslik,
            liste,
            havuz: Vec::new(),
            dil,
        }
    }

    pub fn guncelle(
        &mut self,
        kaybolanlar: &[Kaybolan],
        dugumler: &[Dugum],
        gizli_goster: bool,
    ) {
        let m = metin(self.dil);
        let suzulen = gorunur_kaybolanlar(kaybolanlar, dugumler, gizli_goster);

        if suzulen.is_empty() {
            self.kok.set_visible(false);
            return;
        }

        self.kok.set_visible(true);
        self.baslik
            .set_text(&format!("{} ({})", m.robotik_kaybolanlar_baslik, suzulen.len()));

        let adet = suzulen.len().min(20);
        while self.havuz.len() < adet {
            let s = kaybolan_satiri_kur();
            self.liste.append(&s.kutu);
            self.havuz.push(s);
        }

        for (i, satir) in self.havuz.iter().enumerate() {
            let Some(k) = suzulen.get(i) else {
                satir.kutu.set_visible(false);
                continue;
            };
            satir.kutu.set_visible(true);
            satir.ad.set_text(&k.dugum);
            let saat = saat_dakika_saniye(k.zaman_ms);
            satir
                .saat
                .set_text(&doldur(m.robotik_son_gorulme, &[("saat", &saat)]));
        }
    }
}

pub struct NodeListesiKarti {
    pub kok: gtk::Box,
    arama: gtk::SearchEntry,
    alinmayan_not: gtk::Label,
    bos_etiket: gtk::Label,
    liste_kutu: gtk::Box,
    havuz: Vec<NodeSatir>,
    acik_adlar: Rc<RefCell<HashSet<String>>>,
    dil: Dil,
    kopyala_cb: Rc<dyn Fn(&str)>,
}

impl NodeListesiKarti {
    pub fn yeni(dil: Dil, filtre_degisti: Rc<dyn Fn()>, kopyala_cb: Rc<dyn Fn(&str)>) -> Self {
        let m = metin(dil);
        let kok = kart_kutusu(Some(m.robotik_nodelar_baslik));

        let arama = gtk::SearchEntry::new();
        arama.set_placeholder_text(Some(m.robotik_node_arama_ipucu));
        arama.set_hexpand(true);
        arama.set_width_chars(10);
        arama.connect_search_changed(move |_| filtre_degisti());
        kok.append(&arama);

        let alinmayan_not = gtk::Label::new(None);
        alinmayan_not.set_xalign(0.0);
        alinmayan_not.set_wrap(true);
        alinmayan_not.add_css_class("soluk-yazi");
        alinmayan_not.set_visible(false);
        kok.append(&alinmayan_not);

        let bos_etiket = gtk::Label::new(None);
        bos_etiket.set_text(m.robotik_node_bos);
        bos_etiket.set_xalign(0.0);
        bos_etiket.add_css_class("soluk-yazi");
        bos_etiket.set_visible(false);
        kok.append(&bos_etiket);

        let liste_kutu = gtk::Box::new(gtk::Orientation::Vertical, 6);
        kok.append(&liste_kutu);

        Self {
            kok,
            arama,
            alinmayan_not,
            bos_etiket,
            liste_kutu,
            havuz: Vec::new(),
            acik_adlar: Rc::new(RefCell::new(HashSet::new())),
            dil,
            kopyala_cb,
        }
    }

    pub fn guncelle(
        &mut self,
        dugumler: &[Dugum],
        alinmayan: u64,
        surecler: &HashMap<(u32, u64), SurecKaynak>,
        gizli_goster: bool,
        ros1: bool,
    ) {
        let dil = self.dil;
        let m = metin(dil);

        if alinmayan > 0 {
            self.alinmayan_not
                .set_text(&doldur(m.robotik_alinmayan_not, &[("adet", &alinmayan.to_string())]));
            self.alinmayan_not.set_visible(true);
        } else {
            self.alinmayan_not.set_visible(false);
        }

        let aranan = self.arama.text().trim().to_lowercase();
        let gorunurler: Vec<(&Dugum, String)> = dugumler
            .iter()
            .filter(|d| d.durum != DugumDurumu::Kayboldu)
            .filter(|d| gizli_goster || (!d.gizli && !d.kendi))
            .map(|d| (d, d.tam_ad()))
            .filter(|(_, tam)| aranan.is_empty() || tam.to_lowercase().contains(&aranan))
            .collect();

        self.bos_etiket.set_visible(gorunurler.is_empty());

        while self.havuz.len() < gorunurler.len() {
            let s = node_satiri_kur(dil, self.acik_adlar.clone(), self.kopyala_cb.clone());
            self.liste_kutu.append(&s.acilir);
            self.havuz.push(s);
        }

        let acik_kopya: HashSet<String> = self
            .acik_adlar
            .try_borrow()
            .map(|s| s.clone())
            .unwrap_or_default();

        for (i, satir) in self.havuz.iter().enumerate() {
            let Some((dugum, tam_ad)) = gorunurler.get(i) else {
                satir.acilir.set_visible(false);
                continue;
            };
            satir.acilir.set_visible(true);
            satir.ad.set_text(tam_ad);

            if let Ok(mut ad_slot) = satir.guncel_ad.try_borrow_mut() {
                if *ad_slot != *tam_ad {
                    ad_slot.clear();
                    ad_slot.push_str(tam_ad);
                }
            }

            let acik_olmali = acik_kopya.contains(tam_ad.as_str());
            if satir.acilir.is_expanded() != acik_olmali {
                satir.acilir.set_expanded(acik_olmali);
            }

            // CPU/RAM, kesinlik, ortak süreç, başka makine, süreç bitti
            let mut parcalar: Vec<String> = Vec::new();
            if dugum.makine == Some(Makine::Baska) {
                parcalar.push(m.robotik_baska_makine.to_owned());
            } else if let Some(k) = surec_kaynak_esle(dugum.pid, dugum.surec_baslangic, surecler) {
                parcalar.push(format!(
                    "{} · {}",
                    yuzde_ondalik(k.cpu_yuzde, dil),
                    bayt(k.ram_bayt, dil)
                ));
            }
            match dugum.kesinlik {
                Kesinlik::Kesin => {}
                Kesinlik::Olasi => parcalar.push(m.robotik_kesinlik_olasi.to_owned()),
                Kesinlik::Bilinmiyor => {
                    if dugum.makine != Some(Makine::Baska) {
                        parcalar.push(m.robotik_kesinlik_bilinmiyor.to_owned());
                    }
                }
            }
            if let Some(n) = dugum.surecteki_node.filter(|&n| n > 1) {
                parcalar.push(doldur(m.robotik_ortak_surec, &[("adet", &n.to_string())]));
            }
            if dugum.surec == Some(SurecDurumu::Bitti) {
                parcalar.push(m.robotik_surec_bitti.to_owned());
            }

            if parcalar.is_empty() {
                satir.kaynak.set_visible(false);
            } else {
                satir.kaynak.set_text(&parcalar.join(" · "));
                satir.kaynak.set_visible(true);
            }

            if dugum.ayni_adli > 1 {
                satir.uyari_rozet.set_text(&doldur(
                    m.robotik_ad_cakismasi,
                    &[("adet", &dugum.ayni_adli.to_string())],
                ));
                satir.uyari_rozet.set_visible(true);
            } else {
                satir.uyari_rozet.set_visible(false);
            }

            let komut = node_bilgi_komutu(tam_ad, ros1);
            satir.kopyala_dugme.set_visible(komut.is_some());
            if let Ok(mut k) = satir.guncel_komut.try_borrow_mut() {
                *k = komut;
            }

            let yayin_s = if dugum.yayinlar.is_empty() {
                m.robotik_liste_yok.to_owned()
            } else {
                dugum.yayinlar.join(", ")
            };
            satir
                .yayin_etiket
                .set_text(&format!("{}: {yayin_s}", m.robotik_yayinladiklari));

            let abone_s = if dugum.abonelikler.is_empty() {
                m.robotik_liste_yok.to_owned()
            } else {
                dugum.abonelikler.join(", ")
            };
            satir
                .abone_etiket
                .set_text(&format!("{}: {abone_s}", m.robotik_dinledikleri));
        }
    }
}

fn kaybolan_satiri_kur() -> KaybolanSatir {
    let kutu = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let ad = gtk::Label::new(None);
    ad.set_xalign(0.0);
    ad.set_hexpand(true);
    ad.set_ellipsize(pango::EllipsizeMode::End);
    ad.add_css_class("kenar-baslik");

    let saat = gtk::Label::new(None);
    saat.set_xalign(1.0);
    saat.add_css_class("soluk-yazi");
    saat.add_css_class("sayisal");

    kutu.append(&ad);
    kutu.append(&saat);
    KaybolanSatir { kutu, ad, saat }
}

fn node_satiri_kur(
    dil: Dil,
    acik_adlar: Rc<RefCell<HashSet<String>>>,
    kopyala_cb: Rc<dyn Fn(&str)>,
) -> NodeSatir {
    let m = metin(dil);

    let baslik_kutu = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    baslik_kutu.set_hexpand(true);

    let sol = gtk::Box::new(gtk::Orientation::Vertical, 2);
    sol.set_hexpand(true);

    let ad = gtk::Label::new(None);
    ad.set_xalign(0.0);
    ad.set_ellipsize(pango::EllipsizeMode::End);
    ad.add_css_class("kenar-baslik");

    let kaynak = gtk::Label::new(None);
    kaynak.set_xalign(0.0);
    kaynak.set_wrap(true);
    kaynak.add_css_class("soluk-yazi");
    kaynak.add_css_class("sayisal");

    sol.append(&ad);
    sol.append(&kaynak);

    let uyari_rozet = gtk::Label::new(None);
    uyari_rozet.set_halign(gtk::Align::Start);
    uyari_rozet.set_hexpand(false);
    uyari_rozet.add_css_class("durum-rozet");
    durum_sinifi_uygula(&uyari_rozet, Durum::Uyari);
    uyari_rozet.set_valign(gtk::Align::Center);
    uyari_rozet.set_visible(false);

    let guncel_komut: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
    let kopyala_dugme = gtk::Button::from_icon_name("edit-copy-symbolic");
    kopyala_dugme.set_tooltip_text(Some(m.robotik_komut_kopyala));
    kopyala_dugme.add_css_class("flat");
    kopyala_dugme.set_valign(gtk::Align::Center);
    {
        let k_tut = guncel_komut.clone();
        kopyala_dugme.connect_clicked(move |_| {
            let komut = k_tut.try_borrow().ok().and_then(|k| k.clone());
            if let Some(k) = komut {
                kopyala_cb(&k);
            }
        });
    }

    baslik_kutu.append(&sol);
    baslik_kutu.append(&uyari_rozet);
    baslik_kutu.append(&kopyala_dugme);

    let icerik = gtk::Box::new(gtk::Orientation::Vertical, 4);
    icerik.set_margin_top(4);
    icerik.set_margin_bottom(4);
    icerik.set_margin_start(16);

    let yayin_etiket = gtk::Label::new(None);
    yayin_etiket.set_xalign(0.0);
    yayin_etiket.set_wrap(true);
    yayin_etiket.add_css_class("soluk-yazi");

    let abone_etiket = gtk::Label::new(None);
    abone_etiket.set_xalign(0.0);
    abone_etiket.set_wrap(true);
    abone_etiket.add_css_class("soluk-yazi");

    icerik.append(&yayin_etiket);
    icerik.append(&abone_etiket);

    let acilir = gtk::Expander::new(None);
    acilir.set_label_widget(Some(&baslik_kutu));
    acilir.set_child(Some(&icerik));
    acilir.add_css_class("neden-satir");

    let guncel_ad: Rc<RefCell<String>> = Rc::new(RefCell::new(String::new()));
    {
        let ad_k = guncel_ad.clone();
        acilir.connect_expanded_notify(move |exp| {
            let ad_s = ad_k.try_borrow().ok().map(|s| s.clone());
            if let Some(a) = ad_s.filter(|s| !s.is_empty()) {
                if let Ok(mut kume) = acik_adlar.try_borrow_mut() {
                    if exp.is_expanded() {
                        kume.insert(a);
                    } else {
                        kume.remove(&a);
                    }
                }
            }
        });
    }

    NodeSatir {
        acilir,
        ad,
        kaynak,
        uyari_rozet,
        kopyala_dugme,
        yayin_etiket,
        abone_etiket,
        guncel_ad,
        guncel_komut,
    }
}
