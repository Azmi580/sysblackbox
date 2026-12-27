//! Gruplu kenar çubuğu: sayfaları `SayfaGrubu` altında listeler, boş veya
//! tüm satırları gizli grupların başlıklarını gizler ve seçimi sayfa kimliğine
//! göre yönetir.

use std::collections::HashMap;

use adw::prelude::*;
use ortak::metin::Metin;

use crate::renk::durum_sinifi_uygula;
use crate::sayfalar::{gorunur_gruplar, KenarGorsel, KenarOzet, Sayfa, SayfaGrubu};

struct SatirBileseni {
    grup: SayfaGrubu,
    satir: gtk::ListBoxRow,
    deger: gtk::Label,
    grafik: Option<gtk::DrawingArea>,
    olcum_bagimli: bool,
    varsayilan_ozet: &'static str,
}

pub struct KenarCubugu {
    pub liste: gtk::ListBox,
    grup_basliklari: HashMap<SayfaGrubu, gtk::ListBoxRow>,
    satirlar: HashMap<&'static str, SatirBileseni>,
    sira: Vec<&'static str>,
}

impl KenarCubugu {
    pub fn yeni(sayfalar: &[Box<dyn Sayfa>], m: &'static Metin) -> Self {
        let liste = gtk::ListBox::new();
        liste.add_css_class("navigation-sidebar");
        liste.set_selection_mode(gtk::SelectionMode::Single);
        liste.set_activate_on_single_click(true);

        let mut grup_basliklari = HashMap::new();
        let mut satirlar = HashMap::new();
        let mut sira = Vec::with_capacity(sayfalar.len());

        for grup in SayfaGrubu::TUMU {
            let baslik_etiket = gtk::Label::new(None);
            baslik_etiket.set_text(grup.baslik(m));
            baslik_etiket.set_xalign(0.0);
            baslik_etiket.add_css_class("grup-baslik");

            let baslik_satir = gtk::ListBoxRow::new();
            baslik_satir.set_selectable(false);
            baslik_satir.set_activatable(false);
            baslik_satir.add_css_class("grup-baslik-satir");
            baslik_satir.set_child(Some(&baslik_etiket));
            liste.append(&baslik_satir);
            grup_basliklari.insert(grup, baslik_satir);

            for sayfa in sayfalar.iter().filter(|s| s.grup() == grup) {
                let kimlik = sayfa.kimlik();
                let (satir, deger, grafik) = satir_kur(sayfa.as_ref());
                satir.set_visible(sayfa.kullanilabilir(None));
                liste.append(&satir);
                satirlar.insert(
                    kimlik,
                    SatirBileseni {
                        grup,
                        satir,
                        deger,
                        grafik,
                        olcum_bagimli: sayfa.olcum_bagimli(),
                        varsayilan_ozet: sayfa.baslangic_ozeti(),
                    },
                );
                sira.push(kimlik);
            }
        }

        let kenar = Self {
            liste,
            grup_basliklari,
            satirlar,
            sira,
        };
        kenar.grup_basliklarini_yenile();
        kenar
    }

    /// Satır etkinleştirildiğinde seçilen sayfa kimliğini ileten geri çağrımı bağlar.
    pub fn secim_bagla<F: Fn(&str) + 'static>(&self, f: F) {
        self.liste.connect_row_activated(move |_liste, satir| {
            let kimlik = satir.widget_name();
            if !kimlik.is_empty() {
                f(kimlik.as_str());
            }
        });
    }

    /// Verilen kimliğe ait satırı vurgular (programatik seçim).
    pub fn secili_goster(&self, kimlik: &str) {
        if let Some(b) = self.satirlar.get(kimlik) {
            self.liste.select_row(Some(&b.satir));
        }
    }

    /// Bir sayfanın görünürlüğünü günceller; değişiklik yoksa grup başlıklarını yeniden hesaplamaz.
    pub fn gorunurluk_ayarla(&self, kimlik: &str, gorunur: bool) {
        let Some(b) = self.satirlar.get(kimlik) else {
            return;
        };
        if b.satir.is_visible() == gorunur {
            return;
        }
        b.satir.set_visible(gorunur);
        self.grup_basliklarini_yenile();
    }

    /// Bir sayfanın özet metnini ve durum rengini günceller.
    pub fn ozet_guncelle(&self, kimlik: &str, ozet: &KenarOzet) {
        let Some(b) = self.satirlar.get(kimlik) else {
            return;
        };
        b.deger.set_text(&ozet.metin);
        match ozet.durum {
            Some(d) => durum_sinifi_uygula(&b.deger, d),
            None => {
                for sinif in ["durum-normal", "durum-uyari", "durum-kritik", "durum-bilgi"] {
                    b.deger.remove_css_class(sinif);
                }
            }
        }
    }

    /// Bağlantı koptuğunda ölçüm tabanlı satırların özetlerini sıfırlar.
    pub fn olcum_ozetlerini_temizle(&self) {
        for b in self.satirlar.values() {
            if b.olcum_bagimli {
                b.deger.set_text(b.varsayilan_ozet);
                for sinif in ["durum-normal", "durum-uyari", "durum-kritik", "durum-bilgi"] {
                    b.deger.remove_css_class(sinif);
                }
            }
        }
        self.grafikleri_ciz();
    }

    /// Tüm mini grafikleri yeniden çizim kuyruğuna alır.
    pub fn grafikleri_ciz(&self) {
        for b in self.satirlar.values() {
            if let Some(ref g) = b.grafik {
                g.queue_draw();
            }
        }
    }

    fn grup_basliklarini_yenile(&self) {
        let durumlar: Vec<(SayfaGrubu, bool)> = self
            .sira
            .iter()
            .filter_map(|k| self.satirlar.get(k))
            .map(|b| (b.grup, b.satir.is_visible()))
            .collect();
        let acik_gruplar = gorunur_gruplar(&durumlar);

        for (grup, satir) in &self.grup_basliklari {
            satir.set_visible(acik_gruplar.contains(grup));
        }
    }
}

fn satir_kur(sayfa: &dyn Sayfa) -> (gtk::ListBoxRow, gtk::Label, Option<gtk::DrawingArea>) {
    let kutu = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    kutu.add_css_class("kenar-satir");

    let metin_kutu = gtk::Box::new(gtk::Orientation::Vertical, 2);
    metin_kutu.set_hexpand(true);
    metin_kutu.set_valign(gtk::Align::Center);

    let baslik = gtk::Label::new(None);
    baslik.set_text(sayfa.baslik());
    baslik.set_xalign(0.0);
    baslik.add_css_class("kenar-baslik");

    let deger = gtk::Label::new(None);
    deger.set_text(sayfa.baslangic_ozeti());
    deger.set_xalign(0.0);
    deger.set_ellipsize(gtk::pango::EllipsizeMode::End);
    deger.add_css_class("kenar-deger");
    deger.add_css_class("soluk-yazi");

    metin_kutu.append(&baslik);
    metin_kutu.append(&deger);
    kutu.append(&metin_kutu);

    let grafik = match sayfa.kenar_gorseli() {
        KenarGorsel::MiniGrafik(alan) => {
            kutu.append(&alan);
            Some(alan)
        }
        KenarGorsel::Simge(simge_adi) => {
            let simge = gtk::Image::from_icon_name(simge_adi);
            simge.set_pixel_size(20);
            simge.set_valign(gtk::Align::Center);
            simge.add_css_class("soluk-yazi");
            kutu.append(&simge);
            None
        }
    };

    let satir = gtk::ListBoxRow::new();
    satir.set_widget_name(sayfa.kimlik());
    satir.set_child(Some(&kutu));
    (satir, deger, grafik)
}
