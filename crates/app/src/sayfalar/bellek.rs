//! Bellek sayfası: RAM kullanımı, önbellek, kullanılabilir bellek, bölümlü çubuk,
//! geçmiş grafiği ve (varsa) takas alanı.

use std::cell::Cell;
use std::rc::Rc;

use gtk::pango;
use gtk::prelude::*;

use ortak::ayar::Ayar;
use ortak::metin::metin;
use ortak::olcum::{Bellek, Olcum};

use crate::bicim::{bayt, oran, pencere_suresi, yuzde_tam};
use crate::grafik::{bolumlu_cubuk_ciz, cizgi_grafik_ciz, CizgiGrafikAyar};
use crate::renk::{Durum, RenkPaleti, RAM_KRITIK_YUZDE, RAM_UYARI_YUZDE};
use crate::sayfalar::{
    kart_kutusu, sayfa_sarici, CizimBaglami, DurumRozet, KenarGorsel, KenarOzet, MetrikBlok,
    Sayfa, SayfaGrubu,
};

#[derive(Clone, Copy, Default)]
struct BellekCubukVeri {
    kullanilan_oran: f64,
    onbellek_oran: f64,
    takas_oran: f64,
}

pub struct BellekSayfasi {
    pub kok: gtk::ScrolledWindow,
    durum_rozet: DurumRozet,
    buyuk_yuzde: gtk::Label,
    ozet_boyut: gtk::Label,
    ram_cubuk: gtk::DrawingArea,
    kullanilan_blok: MetrikBlok,
    onbellek_blok: MetrikBlok,
    kullanilabilir_blok: MetrikBlok,
    toplam_blok: MetrikBlok,
    ram_grafik: gtk::DrawingArea,
    takas_kart: gtk::Box,
    takas_ozet: gtk::Label,
    takas_yuzde: gtk::Label,
    takas_cubuk: gtk::DrawingArea,
    takas_grafik: gtk::DrawingArea,
    cubuk_veri: Rc<Cell<BellekCubukVeri>>,
    baglam: CizimBaglami,
}

impl BellekSayfasi {
    pub fn yeni(baglam: CizimBaglami, ayar: &Ayar) -> Self {
        let dil = baglam.dil;
        let m = metin(dil);
        let icerik = gtk::Box::new(gtk::Orientation::Vertical, 16);
        let cubuk_veri = Rc::new(Cell::new(BellekCubukVeri::default()));

        // RAM kartı
        let ram_kart = kart_kutusu(None);

        let ust_satir = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        let baslik = gtk::Label::new(None);
        baslik.set_text(m.bellek_baslik);
        baslik.set_xalign(0.0);
        baslik.set_hexpand(true);
        baslik.add_css_class("bolum-baslik");

        let durum_rozet = DurumRozet::yeni(dil);
        ust_satir.append(&baslik);
        ust_satir.append(&durum_rozet.etiket);
        ram_kart.append(&ust_satir);

        let ozet_satir = gtk::FlowBox::new();
        ozet_satir.set_selection_mode(gtk::SelectionMode::None);
        ozet_satir.set_homogeneous(false);
        ozet_satir.set_column_spacing(16);
        ozet_satir.set_row_spacing(4);
        ozet_satir.set_min_children_per_line(1);
        ozet_satir.set_max_children_per_line(2);

        let buyuk_yuzde = gtk::Label::new(None);
        buyuk_yuzde.set_text("—");
        buyuk_yuzde.set_xalign(0.0);
        buyuk_yuzde.add_css_class("buyuk-yuzde");

        let ozet_boyut = gtk::Label::new(None);
        ozet_boyut.set_text("—");
        ozet_boyut.set_xalign(0.0);
        ozet_boyut.set_valign(gtk::Align::End);
        ozet_boyut.set_margin_bottom(6);
        ozet_boyut.set_ellipsize(pango::EllipsizeMode::End);
        ozet_boyut.add_css_class("orta-deger");

        ozet_satir.insert(&buyuk_yuzde, -1);
        ozet_satir.insert(&ozet_boyut, -1);
        ram_kart.append(&ozet_satir);

        // Bölümlü bellek çubuğu
        let ram_cubuk = gtk::DrawingArea::new();
        ram_cubuk.set_content_height(18);
        ram_cubuk.set_hexpand(true);
        {
            let b = baglam.clone();
            let veri = cubuk_veri.clone();
            ram_cubuk.set_draw_func(move |_area, cr, w, h| {
                let palet = RenkPaleti::al(b.palet.get(), b.koyu.get());
                let v = veri.get();
                bolumlu_cubuk_ciz(
                    cr,
                    w,
                    h,
                    &[
                        (v.kullanilan_oran, palet.bellek),
                        (v.onbellek_oran, palet.onbellek),
                    ],
                    palet.cubuk_arka,
                );
            });
        }
        ram_kart.append(&ram_cubuk);

        // Renk açıklaması (dar pencerede satıra akar)
        let aciklama = gtk::FlowBox::new();
        aciklama.set_selection_mode(gtk::SelectionMode::None);
        aciklama.set_homogeneous(false);
        aciklama.set_column_spacing(16);
        aciklama.set_row_spacing(6);
        aciklama.set_min_children_per_line(1);
        aciklama.set_max_children_per_line(3);
        aciklama.insert(&renk_aciklama_ogesi("nokta-bellek", m.bellek_kullanilan), -1);
        aciklama.insert(&renk_aciklama_ogesi("nokta-onbellek", m.bellek_onbellek), -1);
        aciklama.insert(&renk_aciklama_ogesi("nokta-bos", m.bellek_kullanilabilir), -1);
        ram_kart.append(&aciklama);

        // Sayısal döküm
        let dokum = gtk::FlowBox::new();
        dokum.set_selection_mode(gtk::SelectionMode::None);
        dokum.set_homogeneous(true);
        dokum.set_column_spacing(12);
        dokum.set_row_spacing(8);
        dokum.set_min_children_per_line(1);
        dokum.set_max_children_per_line(4);

        let kullanilan_blok = MetrikBlok::yeni(m.bellek_kullanilan);
        let onbellek_blok = MetrikBlok::yeni(m.bellek_onbellek);
        let kullanilabilir_blok = MetrikBlok::yeni(m.bellek_kullanilabilir);
        let toplam_blok = MetrikBlok::yeni(m.bellek_toplam);

        dokum.insert(&kullanilan_blok.kutu, -1);
        dokum.insert(&onbellek_blok.kutu, -1);
        dokum.insert(&kullanilabilir_blok.kutu, -1);
        dokum.insert(&toplam_blok.kutu, -1);
        ram_kart.append(&dokum);

        // Geçmiş grafiği
        let grafik_ust = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let grafik_ad = gtk::Label::new(None);
        grafik_ad.set_text(m.bellek_kullanim_gecmisi);
        grafik_ad.set_xalign(0.0);
        grafik_ad.set_hexpand(true);
        grafik_ad.add_css_class("soluk-yazi");

        let pencere = gtk::Label::new(None);
        pencere.set_text(&pencere_suresi(ayar.gecmis_sn, dil));
        pencere.add_css_class("soluk-yazi");

        grafik_ust.append(&grafik_ad);
        grafik_ust.append(&pencere);
        ram_kart.append(&grafik_ust);

        let ram_grafik = gtk::DrawingArea::new();
        ram_grafik.set_content_height(145);
        ram_grafik.set_hexpand(true);
        {
            let b = baglam.clone();
            ram_grafik.set_draw_func(move |_area, cr, w, h| {
                let palet = RenkPaleti::al(b.palet.get(), b.koyu.get());
                let gecmis = b.gecmis.borrow();
                let grafik_ayar = CizgiGrafikAyar::yuzde_buyuk(b.dil);
                cizgi_grafik_ciz(
                    cr,
                    w,
                    h,
                    &[(&gecmis.bellek_yuzde, palet.bellek)],
                    &grafik_ayar,
                    &palet,
                );
            });
        }
        ram_kart.append(&ram_grafik);
        icerik.append(&ram_kart);

        // Takas kartı (takas toplamı 0 ise gizlenir)
        let takas_kart = kart_kutusu(None);
        takas_kart.set_visible(false);

        let takas_ust = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        let takas_baslik = gtk::Label::new(None);
        takas_baslik.set_text(m.bellek_takas_baslik);
        takas_baslik.set_xalign(0.0);
        takas_baslik.set_hexpand(true);
        takas_baslik.set_ellipsize(pango::EllipsizeMode::End);
        takas_baslik.add_css_class("bolum-baslik");

        let takas_ozet = gtk::Label::new(None);
        takas_ozet.set_text("—");
        takas_ozet.add_css_class("sayisal");

        let takas_yuzde = gtk::Label::new(None);
        takas_yuzde.set_text("—");
        takas_yuzde.add_css_class("orta-deger");

        takas_ust.append(&takas_baslik);
        takas_ust.append(&takas_ozet);
        takas_ust.append(&takas_yuzde);
        takas_kart.append(&takas_ust);

        let takas_cubuk = gtk::DrawingArea::new();
        takas_cubuk.set_content_height(12);
        takas_cubuk.set_hexpand(true);
        {
            let b = baglam.clone();
            let veri = cubuk_veri.clone();
            takas_cubuk.set_draw_func(move |_area, cr, w, h| {
                let palet = RenkPaleti::al(b.palet.get(), b.koyu.get());
                let v = veri.get();
                bolumlu_cubuk_ciz(cr, w, h, &[(v.takas_oran, palet.takas)], palet.cubuk_arka);
            });
        }
        takas_kart.append(&takas_cubuk);

        let takas_grafik = gtk::DrawingArea::new();
        takas_grafik.set_content_height(100);
        takas_grafik.set_hexpand(true);
        {
            let b = baglam.clone();
            takas_grafik.set_draw_func(move |_area, cr, w, h| {
                let palet = RenkPaleti::al(b.palet.get(), b.koyu.get());
                let gecmis = b.gecmis.borrow();
                let grafik_ayar = CizgiGrafikAyar::yuzde_buyuk(b.dil);
                cizgi_grafik_ciz(
                    cr,
                    w,
                    h,
                    &[(&gecmis.takas_yuzde, palet.takas)],
                    &grafik_ayar,
                    &palet,
                );
            });
        }
        takas_kart.append(&takas_grafik);
        icerik.append(&takas_kart);

        let kok = sayfa_sarici(&icerik);

        Self {
            kok,
            durum_rozet,
            buyuk_yuzde,
            ozet_boyut,
            ram_cubuk,
            kullanilan_blok,
            onbellek_blok,
            kullanilabilir_blok,
            toplam_blok,
            ram_grafik,
            takas_kart,
            takas_ozet,
            takas_yuzde,
            takas_cubuk,
            takas_grafik,
            cubuk_veri,
            baglam,
        }
    }

    pub fn guncelle(&self, bellek: &Bellek) {
        let dil = self.baglam.dil;
        let ram_oran = oran(bellek.kullanilan, bellek.toplam);
        let ram_yuzde = (ram_oran * 100.0) as f32;
        let onbellek_oran = oran(bellek.onbellek, bellek.toplam).min((1.0 - ram_oran).max(0.0));
        let takas_oran = oran(bellek.takas_kullanilan, bellek.takas_toplam);

        self.cubuk_veri.set(BellekCubukVeri {
            kullanilan_oran: ram_oran,
            onbellek_oran,
            takas_oran,
        });

        let durum = Durum::esikten(ram_yuzde as f64, RAM_UYARI_YUZDE, RAM_KRITIK_YUZDE);
        self.durum_rozet.guncelle(durum);

        self.buyuk_yuzde.set_text(&yuzde_tam(ram_yuzde, dil));
        self.ozet_boyut.set_text(&format!(
            "{} / {}",
            bayt(bellek.kullanilan, dil),
            bayt(bellek.toplam, dil)
        ));

        self.kullanilan_blok
            .deger
            .set_text(&bayt(bellek.kullanilan, dil));
        self.onbellek_blok
            .deger
            .set_text(&bayt(bellek.onbellek, dil));
        self.kullanilabilir_blok
            .deger
            .set_text(&bayt(bellek.kullanilabilir, dil));
        self.toplam_blok.deger.set_text(&bayt(bellek.toplam, dil));

        if bellek.takas_toplam == 0 {
            self.takas_kart.set_visible(false);
        } else {
            self.takas_kart.set_visible(true);
            self.takas_ozet.set_text(&format!(
                "{} / {}",
                bayt(bellek.takas_kullanilan, dil),
                bayt(bellek.takas_toplam, dil)
            ));
            self.takas_yuzde
                .set_text(&yuzde_tam((takas_oran * 100.0) as f32, dil));
        }

        self.grafikleri_ciz();
    }

    pub fn temizle(&self) {
        self.cubuk_veri.set(BellekCubukVeri::default());
        self.durum_rozet.guncelle(Durum::Normal);
        self.buyuk_yuzde.set_text("—");
        self.ozet_boyut.set_text("—");
        self.kullanilan_blok.deger.set_text("—");
        self.onbellek_blok.deger.set_text("—");
        self.kullanilabilir_blok.deger.set_text("—");
        self.toplam_blok.deger.set_text("—");
        self.takas_ozet.set_text("—");
        self.takas_yuzde.set_text("—");
        self.grafikleri_ciz();
    }

    pub fn grafikleri_ciz(&self) {
        self.ram_cubuk.queue_draw();
        self.ram_grafik.queue_draw();
        if self.takas_kart.is_visible() {
            self.takas_cubuk.queue_draw();
            self.takas_grafik.queue_draw();
        }
    }
}

impl Sayfa for BellekSayfasi {
    fn kimlik(&self) -> &'static str {
        "bellek"
    }

    fn baslik(&self) -> &'static str {
        metin(self.baglam.dil).sayfa_bellek
    }

    fn grup(&self) -> SayfaGrubu {
        SayfaGrubu::Donanim
    }

    fn kok(&self) -> gtk::Widget {
        self.kok.clone().upcast()
    }

    fn kenar_gorseli(&self) -> KenarGorsel {
        let grafik = gtk::DrawingArea::new();
        grafik.set_content_width(60);
        grafik.set_content_height(30);
        grafik.set_valign(gtk::Align::Center);
        let b = self.baglam.clone();
        grafik.set_draw_func(move |_area, cr, w, h| {
            let palet = RenkPaleti::al(b.palet.get(), b.koyu.get());
            let gecmis = b.gecmis.borrow();
            let ayar = CizgiGrafikAyar::mini_yuzde();
            cizgi_grafik_ciz(
                cr,
                w,
                h,
                &[(&gecmis.bellek_yuzde, palet.bellek)],
                &ayar,
                &palet,
            );
        });
        KenarGorsel::MiniGrafik(grafik)
    }

    fn kenar_ozeti(&self, olcum: &Olcum, _ayar: &Ayar) -> Option<KenarOzet> {
        let dil = self.baglam.dil;
        let ram_oran = oran(olcum.bellek.kullanilan, olcum.bellek.toplam);
        let ram_durum = Durum::esikten(ram_oran * 100.0, RAM_UYARI_YUZDE, RAM_KRITIK_YUZDE);
        let metin_s = if olcum.bellek.toplam > 0 {
            format!(
                "{} / {}",
                bayt(olcum.bellek.kullanilan, dil),
                bayt(olcum.bellek.toplam, dil)
            )
        } else {
            "—".to_owned()
        };
        let durum = if ram_durum == Durum::Normal {
            None
        } else {
            Some(ram_durum)
        };
        Some(KenarOzet {
            metin: metin_s,
            durum,
        })
    }

    fn guncelle(&mut self, olcum: &Olcum, _ayar: &Ayar) {
        BellekSayfasi::guncelle(self, &olcum.bellek);
    }

    fn ciz(&self) {
        self.grafikleri_ciz();
    }

    fn temizle(&mut self) {
        BellekSayfasi::temizle(self);
    }
}

fn renk_aciklama_ogesi(nokta_sinifi: &str, yazi: &str) -> gtk::Box {
    let satir = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    satir.set_valign(gtk::Align::Center);

    let nokta = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    nokta.add_css_class("renk-nokta");
    nokta.add_css_class(nokta_sinifi);
    nokta.set_valign(gtk::Align::Center);

    let etiket = gtk::Label::new(None);
    etiket.set_text(yazi);
    etiket.add_css_class("soluk-yazi");

    satir.append(&nokta);
    satir.append(&etiket);
    satir
}
