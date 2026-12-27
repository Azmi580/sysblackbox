//! Ayarlar penceresinin Görünüm ve Oturum açılışı bölümleri.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver};
use std::thread;

use adw::prelude::*;
use gtk::glib;

use ortak::gorunum::{Gorunum, Palet, Tema};
use ortak::metin::{DilSecimi, Metin};

use crate::ajan_yonet;
use crate::baslangic;
use crate::gorunum::GorunumModeli;

const TEMALAR: [Tema; 3] = [Tema::Sistem, Tema::Acik, Tema::Koyu];
const PALETLER: [Palet; 5] = [
    Palet::Ubuntu,
    Palet::Okyanus,
    Palet::Orman,
    Palet::Neon,
    Palet::RenkKoru,
];
const DILLER: [DilSecimi; 3] = [DilSecimi::Sistem, DilSecimi::Tr, DilSecimi::En];

fn tema_indeks(t: Tema) -> u32 {
    TEMALAR.iter().position(|&x| x == t).unwrap_or(0) as u32
}

fn palet_indeks(p: Palet) -> u32 {
    PALETLER.iter().position(|&x| x == p).unwrap_or(0) as u32
}

fn dil_indeks(d: DilSecimi) -> u32 {
    DILLER.iter().position(|&x| x == d).unwrap_or(0) as u32
}

/// Tema, grafik paleti ve dil seçimlerini menüyle ortak `GorunumModeli` üzerinden kurar.
///
/// Dönen dinleyici kimliği pencere kapanırken `GorunumModeli::dinleyici_kaldir` ile silinmelidir.
pub fn gorunum_grubu_kur(
    model: Rc<GorunumModeli>,
    m: &'static Metin,
) -> (adw::PreferencesGroup, usize) {
    let grup = adw::PreferencesGroup::new();
    grup.set_title(m.ayarlar_grup_gorunum);

    let baslangic = model.gorunum();
    let baslangic_dil = model.dil_secimi();
    let senkron = Rc::new(Cell::new(false));

    // Tema
    let tema_secenekleri = gtk::StringList::new(&[m.tema_sistem, m.tema_acik, m.tema_koyu]);
    let tema_satir = adw::ComboRow::builder()
        .title(glib::markup_escape_text(m.menu_tema))
        .model(&tema_secenekleri)
        .selected(tema_indeks(baslangic.tema))
        .build();
    {
        let model_k = model.clone();
        let senk = senkron.clone();
        tema_satir.connect_selected_notify(move |satir| {
            if senk.get() {
                return;
            }
            if let Some(&tema) = TEMALAR.get(satir.selected() as usize) {
                model_k.tema_ayarla(tema);
            }
        });
    }
    grup.add(&tema_satir);

    // Grafik paleti
    let palet_secenekleri = gtk::StringList::new(&[
        m.palet_ubuntu,
        m.palet_okyanus,
        m.palet_orman,
        m.palet_neon,
        m.palet_renk_koru,
    ]);
    let palet_satir = adw::ComboRow::builder()
        .title(glib::markup_escape_text(m.menu_palet))
        .model(&palet_secenekleri)
        .selected(palet_indeks(baslangic.palet))
        .build();
    {
        let model_k = model.clone();
        let senk = senkron.clone();
        palet_satir.connect_selected_notify(move |satir| {
            if senk.get() {
                return;
            }
            if let Some(&palet) = PALETLER.get(satir.selected() as usize) {
                model_k.palet_ayarla(palet);
            }
        });
    }
    grup.add(&palet_satir);

    // Dil
    let dil_secenekleri = gtk::StringList::new(&[m.dil_sistem, m.dil_tr, m.dil_en]);
    let dil_satir = adw::ComboRow::builder()
        .title(glib::markup_escape_text(m.menu_dil))
        .subtitle(glib::markup_escape_text(m.dil_yeniden_ac_notu))
        .model(&dil_secenekleri)
        .selected(dil_indeks(baslangic_dil))
        .build();
    {
        let model_k = model.clone();
        let senk = senkron.clone();
        dil_satir.connect_selected_notify(move |satir| {
            if senk.get() {
                return;
            }
            if let Some(&dil) = DILLER.get(satir.selected() as usize) {
                model_k.dil_ayarla(dil);
            }
        });
    }
    grup.add(&dil_satir);

    // Başlık menüsünden gelen değişiklikleri Ayarlar penceresine döngüsüz ve zayıf başvuruyla yansıt.
    let tema_zayif = tema_satir.downgrade();
    let palet_zayif = palet_satir.downgrade();
    let dil_zayif = dil_satir.downgrade();
    let dinleyici_id = model.dinleyici_ekle(move |g: Gorunum, d: DilSecimi| {
        senkron.set(true);
        if let Some(satir) = tema_zayif.upgrade() {
            let t_i = tema_indeks(g.tema);
            if satir.selected() != t_i {
                satir.set_selected(t_i);
            }
        }
        if let Some(satir) = palet_zayif.upgrade() {
            let p_i = palet_indeks(g.palet);
            if satir.selected() != p_i {
                satir.set_selected(p_i);
            }
        }
        if let Some(satir) = dil_zayif.upgrade() {
            let d_i = dil_indeks(d);
            if satir.selected() != d_i {
                satir.set_selected(d_i);
            }
        }
        senkron.set(false);
    });

    (grup, dinleyici_id)
}

pub enum BaslangicYanit {
    Tamam(bool),
    Hata { gercek_durum: bool, mesaj: String },
}

/// Oturum açılışında başlatma anahtarının arka plan sonuç alıcısı.
pub struct BaslangicKontrolu {
    pub grup: adw::PreferencesGroup,
    anahtar: gtk::Switch,
    senkron: Rc<Cell<bool>>,
    yanit_rx: Rc<RefCell<Option<Receiver<BaslangicYanit>>>>,
}

impl BaslangicKontrolu {
    pub fn kur(demo: bool, demo_otomatik: Rc<Cell<bool>>, m: &'static Metin) -> Self {
        let grup = adw::PreferencesGroup::new();
        grup.set_title(m.ayarlar_grup_baslangic);

        let baslangic_acik = if demo {
            demo_otomatik.get()
        } else {
            baslangic::ajan_kaydi_durumu()
        };

        let anahtar = gtk::Switch::new();
        anahtar.set_valign(gtk::Align::Center);
        anahtar.set_active(baslangic_acik);

        let satir = adw::ActionRow::builder()
            .title(glib::markup_escape_text(m.ayarlar_baslangic_acik))
            .subtitle(glib::markup_escape_text(m.ayarlar_baslangic_acik_alt))
            .build();
        satir.add_suffix(&anahtar);
        satir.set_activatable_widget(Some(&anahtar));
        grup.add(&satir);

        let senkron = Rc::new(Cell::new(false));
        let yanit_rx: Rc<RefCell<Option<Receiver<BaslangicYanit>>>> = Rc::new(RefCell::new(None));

        {
            let senk = senkron.clone();
            let rx_slot = yanit_rx.clone();
            let demo_oto = demo_otomatik;
            anahtar.connect_state_set(move |sw, yeni_durum| {
                if senk.get() {
                    return glib::Propagation::Proceed;
                }
                if demo {
                    demo_oto.set(yeni_durum);
                    return glib::Propagation::Proceed;
                }

                sw.set_sensitive(false);
                let (tx, rx) = mpsc::sync_channel::<BaslangicYanit>(1);
                if let Ok(mut slot) = rx_slot.try_borrow_mut() {
                    *slot = Some(rx);
                }

                let _ = thread::Builder::new()
                    .name("ayar-baslangic".to_owned())
                    .spawn(move || {
                        let sonuc = ajan_baslangic_uygula(yeni_durum, m);
                        let _ = tx.try_send(sonuc);
                    });

                glib::Propagation::Proceed
            });
        }

        Self {
            grup,
            anahtar,
            senkron,
            yanit_rx,
        }
    }

    /// Arka plandan dönen sonucu arayüze işler; hata varsa iletiyi döndürür.
    pub fn yanit_isle(&self) -> Option<String> {
        let gelen = {
            let mut slot = self.yanit_rx.try_borrow_mut().ok()?;
            let rx = slot.as_ref()?;
            match rx.try_recv() {
                Ok(yanit) => {
                    *slot = None;
                    Some(yanit)
                }
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => {
                    *slot = None;
                    None
                }
            }
        }?;

        self.anahtar.set_sensitive(true);
        match gelen {
            BaslangicYanit::Tamam(durum) => {
                self.senkron.set(true);
                self.anahtar.set_active(durum);
                self.senkron.set(false);
                None
            }
            BaslangicYanit::Hata {
                gercek_durum,
                mesaj,
            } => {
                self.senkron.set(true);
                self.anahtar.set_active(gercek_durum);
                self.senkron.set(false);
                Some(mesaj)
            }
        }
    }
}

fn ajan_baslangic_uygula(acik: bool, m: &'static Metin) -> BaslangicYanit {
    let ajan_yolu = match ajan_yonet::ajan_yolu_bul() {
        Some(yol) => yol,
        None if !acik => PathBuf::from("/usr/bin/sysblackbox-agent"),
        None => {
            // Dosya zaten varsa kapatma/açma için mevcut dosya düzenlenebilir; yoksa ajan yolu şart.
            let dosya_var = baslangic::kullanici_autostart_klasoru()
                .map(|k| k.join(baslangic::AJAN_BASLANGIC_DOSYASI).exists())
                .unwrap_or(false);
            if dosya_var {
                PathBuf::from("/usr/bin/sysblackbox-agent")
            } else {
                return BaslangicYanit::Hata {
                    gercek_durum: baslangic::ajan_kaydi_durumu(),
                    mesaj: m.ayarlar_baslangic_ajan_yok.to_owned(),
                };
            }
        }
    };

    match baslangic::ajan_kaydini_ayarla(acik, &ajan_yolu) {
        Ok(()) => BaslangicYanit::Tamam(baslangic::ajan_kaydi_durumu()),
        Err(hata) => BaslangicYanit::Hata {
            gercek_durum: baslangic::ajan_kaydi_durumu(),
            mesaj: hata.mesaj(m),
        },
    }
}
