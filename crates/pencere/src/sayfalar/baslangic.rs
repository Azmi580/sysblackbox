//! Başlangıç uygulamaları sayfası: `~/.config/autostart` ve `/etc/xdg/autostart`
//! kayıtlarını arka planda okuyup atomik olarak açıp kapatır.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use adw::prelude::*;
use gtk::{glib, pango};
use ortak::metin::{doldur, metin, Dil};

use crate::baslangic::{self, BaslangicHatasi, BaslangicKaydi, Kaynak};
use crate::sayfalar::{kart_kutusu, sayfa_sarici, KenarGorsel, Sayfa, SayfaGrubu};

pub struct BaslangicSayfasi {
    pub kok: gtk::ScrolledWindow,
    dil: Dil,
    liste_kutu: gtk::Box,
    bos_durum: adw::StatusPage,
    demo: bool,
    yukleniyor: Rc<Cell<bool>>,
    etkin_yazma: Rc<Cell<usize>>,
    bildir: Rc<dyn Fn(&str)>,
}

impl BaslangicSayfasi {
    pub fn yeni(dil: Dil, demo: bool, bildir: Rc<dyn Fn(&str)>) -> Self {
        let m = metin(dil);
        let icerik = gtk::Box::new(gtk::Orientation::Vertical, 16);

        let baslik_satir = gtk::Box::new(gtk::Orientation::Vertical, 4);
        let baslik = gtk::Label::new(None);
        baslik.set_text(m.baslangic_baslik);
        baslik.set_xalign(0.0);
        baslik.add_css_class("bolum-baslik");

        let alt_yazi = gtk::Label::new(None);
        alt_yazi.set_text(m.baslangic_aciklama);
        alt_yazi.set_xalign(0.0);
        alt_yazi.set_wrap(true);
        alt_yazi.add_css_class("soluk-yazi");

        baslik_satir.append(&baslik);
        baslik_satir.append(&alt_yazi);
        icerik.append(&baslik_satir);

        let bos_durum = adw::StatusPage::builder()
            .icon_name("system-run-symbolic")
            .title(m.baslangic_bos_baslik)
            .description(m.baslangic_bos_aciklama)
            .vexpand(true)
            .build();
        bos_durum.set_visible(false);

        let liste_kutu = gtk::Box::new(gtk::Orientation::Vertical, 10);

        icerik.append(&bos_durum);
        icerik.append(&liste_kutu);

        let kok = sayfa_sarici(&icerik);

        Self {
            kok,
            dil,
            liste_kutu,
            bos_durum,
            demo,
            yukleniyor: Rc::new(Cell::new(false)),
            etkin_yazma: Rc::new(Cell::new(0)),
            bildir,
        }
    }

    /// Sayfa her açıldığında başlangıç kayıtlarını arka planda yeniler (yazma sürerken atlanır).
    pub fn sayfa_acildi(&mut self) {
        if self.etkin_yazma.get() > 0 || self.yukleniyor.get() {
            return;
        }

        let dil = self.dil;
        if self.demo {
            self.kayitlari_goster(baslangic::demo_kayitlari(dil));
            return;
        }

        self.yukleniyor.set(true);
        let (tx, rx) = mpsc::sync_channel::<Vec<BaslangicKaydi>>(1);
        let _ = thread::Builder::new()
            .name("baslangic-okuyucu".to_owned())
            .spawn(move || {
                let kullanici = baslangic::kullanici_autostart_klasoru();
                let sistem = baslangic::sistem_autostart_klasorleri();
                let masaustleri = baslangic::mevcut_masaustleri();
                let liste = baslangic::listele(kullanici.as_deref(), &sistem, &masaustleri, dil);
                let _ = tx.send(liste);
            });

        let liste_kutu = self.liste_kutu.clone();
        let bos_durum = self.bos_durum.clone();
        let bildir = self.bildir.clone();
        let yukleniyor = self.yukleniyor.clone();
        let etkin_yazma = self.etkin_yazma.clone();
        glib::timeout_add_local(Duration::from_millis(60), move || match rx.try_recv() {
            Ok(kayitlar) => {
                yukleniyor.set(false);
                if etkin_yazma.get() == 0 {
                    kayitlari_yerlestir(
                        &liste_kutu,
                        &bos_durum,
                        kayitlar,
                        dil,
                        false,
                        etkin_yazma.clone(),
                        bildir.clone(),
                    );
                }
                glib::ControlFlow::Break
            }
            Err(mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
            Err(mpsc::TryRecvError::Disconnected) => {
                yukleniyor.set(false);
                glib::ControlFlow::Break
            }
        });
    }

    fn kayitlari_goster(&self, kayitlar: Vec<BaslangicKaydi>) {
        kayitlari_yerlestir(
            &self.liste_kutu,
            &self.bos_durum,
            kayitlar,
            self.dil,
            self.demo,
            self.etkin_yazma.clone(),
            self.bildir.clone(),
        );
    }
}

impl Sayfa for BaslangicSayfasi {
    fn kimlik(&self) -> &'static str {
        "baslangic"
    }

    fn baslik(&self) -> &'static str {
        metin(self.dil).sayfa_baslangic
    }

    fn grup(&self) -> SayfaGrubu {
        SayfaGrubu::Programlar
    }

    fn kok(&self) -> gtk::Widget {
        self.kok.clone().upcast()
    }

    fn kenar_gorseli(&self) -> KenarGorsel {
        KenarGorsel::Simge("system-run-symbolic")
    }

    fn baslangic_ozeti(&self) -> &'static str {
        metin(self.dil).kenar_oturum_acilisi
    }

    fn olcum_bagimli(&self) -> bool {
        false
    }

    fn goster(&mut self) {
        self.sayfa_acildi();
    }
}

fn kayitlari_yerlestir(
    liste_kutu: &gtk::Box,
    bos_durum: &adw::StatusPage,
    kayitlar: Vec<BaslangicKaydi>,
    dil: Dil,
    demo: bool,
    etkin_yazma: Rc<Cell<usize>>,
    bildir: Rc<dyn Fn(&str)>,
) {
    let m = metin(dil);
    while let Some(cocuk) = liste_kutu.first_child() {
        liste_kutu.remove(&cocuk);
    }

    if kayitlar.is_empty() {
        bos_durum.set_visible(true);
        liste_kutu.set_visible(false);
        return;
    }

    bos_durum.set_visible(false);
    liste_kutu.set_visible(true);

    for kayit in kayitlar {
        let kart = kart_kutusu(None);
        let satir = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        satir.set_valign(gtk::Align::Center);

        let metin_kutu = gtk::Box::new(gtk::Orientation::Vertical, 3);
        metin_kutu.set_hexpand(true);

        let ust = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let ad = gtk::Label::new(None);
        ad.set_text(&kayit.ad);
        ad.set_xalign(0.0);
        ad.set_ellipsize(pango::EllipsizeMode::End);
        ad.add_css_class("kenar-baslik");

        let kaynak_etiket = gtk::Label::new(None);
        kaynak_etiket.set_text(match kayit.kaynak {
            Kaynak::Kullanici => m.baslangic_kaynak_kullanici,
            Kaynak::Sistem => m.baslangic_kaynak_sistem,
        });
        kaynak_etiket.add_css_class("soluk-yazi");

        ust.append(&ad);
        ust.append(&kaynak_etiket);
        metin_kutu.append(&ust);

        if !kayit.aciklama.trim().is_empty() {
            let aciklama = gtk::Label::new(None);
            aciklama.set_text(kayit.aciklama.trim());
            aciklama.set_xalign(0.0);
            aciklama.set_wrap(true);
            aciklama.add_css_class("soluk-yazi");
            metin_kutu.append(&aciklama);
        }

        let anahtar = gtk::Switch::new();
        anahtar.set_valign(gtk::Align::Center);
        anahtar.set_active(kayit.etkin);

        let ic_degisim = Rc::new(Cell::new(false));
        let bildir_k = bildir.clone();
        let kaynak_etiket_k = kaynak_etiket.clone();
        let kayit_k = kayit.clone();
        let ic_k = ic_degisim.clone();
        let yazma_k = etkin_yazma.clone();

        anahtar.connect_state_set(move |sw, yeni_durum| {
            if ic_k.get() {
                return glib::Propagation::Proceed;
            }
            if demo {
                bildir_k(m.baslangic_demo_degistirme);
                ic_k.set(true);
                sw.set_active(!yeni_durum);
                ic_k.set(false);
                return glib::Propagation::Stop;
            }

            sw.set_sensitive(false);
            yazma_k.set(yazma_k.get().saturating_add(1));
            let (tx, rx) = mpsc::sync_channel::<Result<(), Option<BaslangicHatasi>>>(1);
            let kayit_is = kayit_k.clone();
            let _ = thread::Builder::new()
                .name("baslangic-yazici".to_owned())
                .spawn(move || {
                    let sonuc = match baslangic::kullanici_autostart_klasoru() {
                        Some(klasor) => baslangic::durum_degistir(&klasor, &kayit_is, yeni_durum)
                            .map(|_| ())
                            .map_err(Some),
                        None => Err(None),
                    };
                    let _ = tx.send(sonuc);
                });

            let sw_k = sw.clone();
            let ic_donus = ic_k.clone();
            let bildir_donus = bildir_k.clone();
            let kaynak_donus = kaynak_etiket_k.clone();
            let yazma_donus = yazma_k.clone();
            let ad_yazi = kayit_k.ad.clone();

            glib::timeout_add_local(Duration::from_millis(50), move || match rx.try_recv() {
                Ok(Ok(())) => {
                    yazma_donus.set(yazma_donus.get().saturating_sub(1));
                    sw_k.set_state(yeni_durum);
                    sw_k.set_sensitive(true);
                    kaynak_donus.set_text(m.baslangic_kaynak_kullanici);
                    let sablon = if yeni_durum {
                        m.baslangic_etkinlestirildi
                    } else {
                        m.baslangic_devre_disi
                    };
                    bildir_donus(&doldur(sablon, &[("ad", &ad_yazi)]));
                    glib::ControlFlow::Break
                }
                Ok(Err(hata)) => {
                    yazma_donus.set(yazma_donus.get().saturating_sub(1));
                    ic_donus.set(true);
                    sw_k.set_active(!yeni_durum);
                    sw_k.set_state(!yeni_durum);
                    ic_donus.set(false);
                    sw_k.set_sensitive(true);
                    let mesaj = match hata {
                        Some(h) => h.mesaj(m),
                        None => m.baslangic_hata_klasor_yok.to_owned(),
                    };
                    bildir_donus(&mesaj);
                    glib::ControlFlow::Break
                }
                Err(mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
                Err(mpsc::TryRecvError::Disconnected) => {
                    yazma_donus.set(yazma_donus.get().saturating_sub(1));
                    ic_donus.set(true);
                    sw_k.set_active(!yeni_durum);
                    ic_donus.set(false);
                    sw_k.set_sensitive(true);
                    glib::ControlFlow::Break
                }
            });

            glib::Propagation::Stop
        });

        satir.append(&metin_kutu);
        satir.append(&anahtar);
        kart.append(&satir);
        liste_kutu.append(&kart);
    }
}
