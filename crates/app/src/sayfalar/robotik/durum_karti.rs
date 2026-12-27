//! Robotik sayfası 1. bölüm: üst durum kartı.
//!
//! ROS sürümü, ağ numarası (domain), node/topic/izlenen sayıları, köprünün kendi
//! yükü ("ölçümün kendi yükü"), durum rozeti, tek cümle ve "Yeniden dene" düğmesi.
//! `hata_ciktisi()` güvenlik gerekçesiyle asla gösterilmez.

use std::num::NonZeroUsize;
use std::rc::Rc;

use adw::prelude::*;

use ortak::metin::{metin, Dil};
use robotik::Goruntu;

use crate::renk::durum_sinifi_uygula;
use crate::robotik_durum::{gorunur_node_sayisi, kopru_durum_ozeti, kopru_yuku_metni};
use crate::sayfalar::{flow_oge_gorunurlugu, kart_kutusu, MetrikBlok};

pub struct DurumKarti {
    pub kok: gtk::Box,
    rozet: gtk::Label,
    cumle: gtk::Label,
    yeniden_dene_dugme: gtk::Button,
    ros_blok: MetrikBlok,
    domain_blok: MetrikBlok,
    node_blok: MetrikBlok,
    topic_blok: MetrikBlok,
    izlenen_blok: MetrikBlok,
    yuk_blok: MetrikBlok,
    cekirdek_sayisi: Option<usize>,
    dil: Dil,
}

impl DurumKarti {
    pub fn yeni(dil: Dil, yeniden_dene: Rc<dyn Fn()>) -> Self {
        let m = metin(dil);
        let kok = kart_kutusu(None);

        let ust = gtk::FlowBox::new();
        ust.set_selection_mode(gtk::SelectionMode::None);
        ust.set_homogeneous(false);
        ust.set_column_spacing(10);
        ust.set_row_spacing(6);
        ust.set_min_children_per_line(1);
        ust.set_max_children_per_line(2);

        let sol = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        sol.set_hexpand(true);
        sol.set_valign(gtk::Align::Center);

        let rozet = gtk::Label::new(None);
        rozet.set_text(m.robotik_durum_rozet_basliyor);
        rozet.set_halign(gtk::Align::Start);
        rozet.set_valign(gtk::Align::Center);
        rozet.set_hexpand(false);
        rozet.add_css_class("durum-rozet");

        let cumle = gtk::Label::new(None);
        cumle.set_text(m.robotik_durum_basliyor);
        cumle.set_xalign(0.0);
        cumle.set_hexpand(true);
        cumle.set_wrap(true);
        cumle.set_valign(gtk::Align::Center);
        cumle.add_css_class("kenar-baslik");

        sol.append(&rozet);
        sol.append(&cumle);

        let yeniden_dene_dugme = gtk::Button::with_label(m.robotik_yeniden_dene);
        yeniden_dene_dugme.set_halign(gtk::Align::End);
        yeniden_dene_dugme.set_valign(gtk::Align::Center);
        yeniden_dene_dugme.set_visible(false);
        yeniden_dene_dugme.connect_clicked(move |_| {
            yeniden_dene();
        });

        ust.insert(&sol, -1);
        ust.insert(&yeniden_dene_dugme, -1);
        flow_oge_gorunurlugu(&yeniden_dene_dugme, false);
        kok.append(&ust);

        let metrikler = gtk::FlowBox::new();
        metrikler.set_selection_mode(gtk::SelectionMode::None);
        metrikler.set_homogeneous(false);
        metrikler.set_column_spacing(18);
        metrikler.set_row_spacing(8);
        metrikler.set_min_children_per_line(1);
        metrikler.set_max_children_per_line(6);

        let ros_blok = MetrikBlok::yeni(m.robotik_ros_surumu);
        let domain_blok = MetrikBlok::yeni(m.robotik_ag_numarasi);
        let node_blok = MetrikBlok::yeni(m.robotik_node_sayisi);
        let topic_blok = MetrikBlok::yeni(m.robotik_topic_sayisi);
        let izlenen_blok = MetrikBlok::yeni(m.robotik_izlenen_sayisi);
        let yuk_blok = MetrikBlok::yeni(m.robotik_kopru_yuku);
        yuk_blok
            .kutu
            .set_tooltip_text(Some(m.robotik_kopru_yuku_ipucu));

        metrikler.insert(&ros_blok.kutu, -1);
        metrikler.insert(&domain_blok.kutu, -1);
        metrikler.insert(&node_blok.kutu, -1);
        metrikler.insert(&topic_blok.kutu, -1);
        metrikler.insert(&izlenen_blok.kutu, -1);
        metrikler.insert(&yuk_blok.kutu, -1);

        flow_oge_gorunurlugu(&ros_blok.kutu, false);
        flow_oge_gorunurlugu(&domain_blok.kutu, false);
        flow_oge_gorunurlugu(&yuk_blok.kutu, false);

        kok.append(&metrikler);

        Self {
            kok,
            rozet,
            cumle,
            yeniden_dene_dugme,
            ros_blok,
            domain_blok,
            node_blok,
            topic_blok,
            izlenen_blok,
            yuk_blok,
            cekirdek_sayisi: std::thread::available_parallelism()
                .ok()
                .map(NonZeroUsize::get),
            dil,
        }
    }

    pub fn guncelle(&self, g: &Goruntu, simdi_ms: u64, gizli_goster: bool) {
        let m = metin(self.dil);
        let ozet = kopru_durum_ozeti(&g.durum, &g.izlenenler, simdi_ms, m);

        self.rozet.set_text(ozet.rozet);
        durum_sinifi_uygula(&self.rozet, ozet.onem);
        self.cumle.set_text(&ozet.cumle);
        flow_oge_gorunurlugu(&self.yeniden_dene_dugme, ozet.yeniden_dene);

        match g.ros.as_ref().filter(|r| !r.ros.trim().is_empty()) {
            Some(ros) => {
                self.ros_blok.deger.set_text(&ros_surum_baslik(&ros.ros));
                flow_oge_gorunurlugu(&self.ros_blok.kutu, true);
            }
            None => flow_oge_gorunurlugu(&self.ros_blok.kutu, false),
        }

        match g.ros.as_ref().and_then(|r| r.domain) {
            Some(domain) => {
                self.domain_blok.deger.set_text(&domain.to_string());
                flow_oge_gorunurlugu(&self.domain_blok.kutu, true);
            }
            None => flow_oge_gorunurlugu(&self.domain_blok.kutu, false),
        }

        let node_sayisi = gorunur_node_sayisi(g, gizli_goster);
        let topic_sayisi = g
            .yuk
            .as_ref()
            .map(|y| y.topic_sayisi as usize)
            .unwrap_or_else(|| g.topicler.len());
        let izlenen_sayisi = g.izlenenler.len();

        self.node_blok.deger.set_text(&node_sayisi.to_string());
        self.topic_blok.deger.set_text(&topic_sayisi.to_string());
        self.izlenen_blok.deger.set_text(&izlenen_sayisi.to_string());

        match g.yuk.as_ref() {
            Some(yuk) => {
                let metin = kopru_yuku_metni(
                    yuk.cpu_yuzde,
                    yuk.rss_bayt,
                    self.cekirdek_sayisi,
                    self.dil,
                );
                self.yuk_blok.deger.set_text(&metin);
                flow_oge_gorunurlugu(&self.yuk_blok.kutu, true);
            }
            None => flow_oge_gorunurlugu(&self.yuk_blok.kutu, false),
        }
    }
}

fn ros_surum_baslik(ham: &str) -> String {
    let temiz = ham.trim();
    let mut harfler = temiz.chars();
    match harfler.next() {
        Some(ilk) => format!("{}{}", ilk.to_uppercase(), harfler.as_str()),
        None => String::new(),
    }
}
