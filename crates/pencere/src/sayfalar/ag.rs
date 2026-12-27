//! Ağ sayfası: fiziksel arayüzlerin toplam indirme/yükleme hızı, arayüz başına
//! iki çizgili canlı hız grafiği ve varsayılan kapalı "Sanal arayüzler" açılırı.
//!
//! IP, MAC, Wi-Fi adı ve bağlantı listesi bilerek gösterilmez.

use gtk::pango;
use gtk::prelude::*;

use ortak::ayar::Ayar;
use ortak::metin::{doldur, metin, Dil, Metin};
use ortak::olcum::{AgArayuzu, AgTuru, AjanSatiri};

use crate::bicim::{hiz, hiz_birimi, ondalik, pencere_suresi};
use crate::gecmis::EN_COK_AG;
use crate::grafik::{cizgi_grafik_ciz, CizgiGrafikAyar};
use crate::renk::RenkPaleti;
use crate::sayfalar::{
    kart_kutusu, sayfa_sarici, CizimBaglami, KenarGorsel, KenarOzet, Sayfa, SayfaGrubu,
};

struct ArayuzKarti {
    tur_etiket: gtk::Label,
    indirme_deger: gtk::Label,
    yukleme_deger: gtk::Label,
    grafik: gtk::DrawingArea,
}

pub struct AgSayfasi {
    pub kok: gtk::ScrolledWindow,
    bos_durum: adw::StatusPage,
    icerik_kutu: gtk::Box,
    toplam_indirme: gtk::Label,
    toplam_yukleme: gtk::Label,
    fiziksel_kutu: gtk::Box,
    fiziksel_adlar: Vec<String>,
    fiziksel_kartlar: Vec<ArayuzKarti>,
    sanal_acilir: gtk::Expander,
    sanal_liste_kutu: gtk::Box,
    sanal_adlar: Vec<String>,
    sanal_kartlar: Vec<ArayuzKarti>,
    baglam: CizimBaglami,
    gecmis_sn: u64,
}

impl AgSayfasi {
    pub fn yeni(baglam: CizimBaglami, ayar: &Ayar) -> Self {
        let dil = baglam.dil;
        let m = metin(dil);
        let ana = gtk::Box::new(gtk::Orientation::Vertical, 16);

        let bos_durum = adw::StatusPage::builder()
            .icon_name("network-transmit-receive-symbolic")
            .title(m.ag_yok_baslik)
            .description(m.ag_yok_aciklama)
            .vexpand(true)
            .build();
        ana.append(&bos_durum);

        let icerik_kutu = gtk::Box::new(gtk::Orientation::Vertical, 16);
        icerik_kutu.set_visible(false);

        // 1. Sonuç: fiziksel arayüzlerin toplam indirme ve yükleme hızı
        let toplam_kart = kart_kutusu(Some(m.ag_toplam_baslik));
        let toplam_akis = gtk::FlowBox::new();
        toplam_akis.set_selection_mode(gtk::SelectionMode::None);
        toplam_akis.set_homogeneous(false);
        toplam_akis.set_column_spacing(24);
        toplam_akis.set_row_spacing(10);
        toplam_akis.set_min_children_per_line(1);
        toplam_akis.set_max_children_per_line(2);

        let (ind_kutu, toplam_indirme) = hiz_gostergesi("nokta-okuma", m.ag_indirme);
        let (yuk_kutu, toplam_yukleme) = hiz_gostergesi("nokta-yazma", m.ag_yukleme);
        toplam_akis.insert(&ind_kutu, -1);
        toplam_akis.insert(&yuk_kutu, -1);
        toplam_kart.append(&toplam_akis);
        icerik_kutu.append(&toplam_kart);

        // 2. Fiziksel arayüz kartları (Kablolu / Kablosuz)
        let fiziksel_kutu = gtk::Box::new(gtk::Orientation::Vertical, 16);
        icerik_kutu.append(&fiziksel_kutu);

        // 3. Sanal arayüzler (köprü, konteyner, VPN) — varsayılan kapalı açılır
        let sanal_ic = gtk::Box::new(gtk::Orientation::Vertical, 12);
        sanal_ic.set_margin_top(10);
        let sanal_not = gtk::Label::new(None);
        sanal_not.set_text(m.ag_sanal_notu);
        sanal_not.set_xalign(0.0);
        sanal_not.set_wrap(true);
        sanal_not.add_css_class("soluk-yazi");
        sanal_ic.append(&sanal_not);

        let sanal_liste_kutu = gtk::Box::new(gtk::Orientation::Vertical, 12);
        sanal_ic.append(&sanal_liste_kutu);

        let sanal_acilir = gtk::Expander::new(None);
        sanal_acilir.set_expanded(false);
        sanal_acilir.set_child(Some(&sanal_ic));
        sanal_acilir.set_visible(false);
        icerik_kutu.append(&sanal_acilir);

        ana.append(&icerik_kutu);
        let kok = sayfa_sarici(&ana);

        Self {
            kok,
            bos_durum,
            icerik_kutu,
            toplam_indirme,
            toplam_yukleme,
            fiziksel_kutu,
            fiziksel_adlar: Vec::new(),
            fiziksel_kartlar: Vec::new(),
            sanal_acilir,
            sanal_liste_kutu,
            sanal_adlar: Vec::new(),
            sanal_kartlar: Vec::new(),
            baglam,
            gecmis_sn: ayar.gecmis_sn,
        }
    }

    fn guncelle_satir(&mut self, satir: &AjanSatiri) {
        let dil = self.baglam.dil;
        let m = metin(dil);
        let adet = satir.ag.len().min(EN_COK_AG);
        if adet == 0 {
            self.bos_durum.set_visible(true);
            self.icerik_kutu.set_visible(false);
            return;
        }
        self.bos_durum.set_visible(false);
        self.icerik_kutu.set_visible(true);

        match satir.ag_toplami() {
            Some((i, y)) => {
                self.toplam_indirme.set_text(&hiz(i, dil));
                self.toplam_yukleme.set_text(&hiz(y, dil));
            }
            None => {
                self.toplam_indirme.set_text("—");
                self.toplam_yukleme.set_text("—");
            }
        }

        let fiziksel: Vec<&AgArayuzu> = satir.ag[..adet]
            .iter()
            .filter(|a| a.tur != AgTuru::Sanal)
            .collect();
        let sanal: Vec<&AgArayuzu> = satir.ag[..adet]
            .iter()
            .filter(|a| a.tur == AgTuru::Sanal)
            .collect();

        let fiz_degisti = fiziksel.len() != self.fiziksel_adlar.len()
            || !fiziksel
                .iter()
                .zip(&self.fiziksel_adlar)
                .all(|(a, ad)| a.ad == *ad);
        if fiz_degisti {
            let yeni_fiz: Vec<String> = fiziksel.iter().map(|a| a.ad.clone()).collect();
            self.fiziksel_kartlar = kartlari_kur(
                &self.fiziksel_kutu,
                &yeni_fiz,
                &self.baglam,
                self.gecmis_sn,
            );
            self.fiziksel_adlar = yeni_fiz;
        }
        self.fiziksel_kutu.set_visible(!fiziksel.is_empty());
        for (kart, a) in self.fiziksel_kartlar.iter().zip(&fiziksel) {
            arayuz_karti_guncelle(kart, a, dil, m);
        }

        let san_degisti = sanal.len() != self.sanal_adlar.len()
            || !sanal
                .iter()
                .zip(&self.sanal_adlar)
                .all(|(a, ad)| a.ad == *ad);
        if san_degisti {
            let yeni_san: Vec<String> = sanal.iter().map(|a| a.ad.clone()).collect();
            self.sanal_kartlar = kartlari_kur(
                &self.sanal_liste_kutu,
                &yeni_san,
                &self.baglam,
                self.gecmis_sn,
            );
            self.sanal_adlar = yeni_san;
        }
        if sanal.is_empty() {
            self.sanal_acilir.set_visible(false);
        } else {
            self.sanal_acilir.set_visible(true);
            self.sanal_acilir.set_label(Some(&doldur(
                m.ag_sanal_baslik,
                &[("adet", &sanal.len().to_string())],
            )));
            for (kart, a) in self.sanal_kartlar.iter().zip(&sanal) {
                arayuz_karti_guncelle(kart, a, dil, m);
            }
        }

        self.grafikleri_ciz();
    }

    fn grafikleri_ciz(&self) {
        for kart in self.fiziksel_kartlar.iter().chain(&self.sanal_kartlar) {
            kart.grafik.queue_draw();
        }
    }
}

impl Sayfa for AgSayfasi {
    fn kimlik(&self) -> &'static str {
        "ag"
    }

    fn baslik(&self) -> &'static str {
        metin(self.baglam.dil).sayfa_ag
    }

    fn grup(&self) -> SayfaGrubu {
        SayfaGrubu::Donanim
    }

    fn kullanilabilir_satirdan(&self, son_satir: Option<&AjanSatiri>) -> bool {
        son_satir.is_none_or(|s| !s.ag.is_empty())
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
            let Ok(gecmis) = b.gecmis.try_borrow() else {
                return;
            };
            let ayar = CizgiGrafikAyar::mini_otomatik(100_000.0);
            cizgi_grafik_ciz(
                cr,
                w,
                h,
                &[(&gecmis.ag_toplam_hiz, palet.disk_okuma)],
                &ayar,
                &palet,
            );
        });
        KenarGorsel::MiniGrafik(grafik)
    }

    fn kenar_ozeti_satirdan(&self, satir: &AjanSatiri, _ayar: &Ayar) -> Option<KenarOzet> {
        let dil = self.baglam.dil;
        let metin_s = match satir.ag_toplami() {
            Some((i, y)) => ag_kenar_hiz_ozeti(i, y, dil),
            None => "—".to_owned(),
        };
        Some(KenarOzet {
            metin: metin_s,
            durum: None,
        })
    }

    fn guncelle_satirdan(&mut self, satir: &AjanSatiri, _ayar: &Ayar) {
        self.guncelle_satir(satir);
    }

    fn ciz(&self) {
        self.grafikleri_ciz();
    }

    fn temizle(&mut self) {
        self.toplam_indirme.set_text("—");
        self.toplam_yukleme.set_text("—");
        for kart in self.fiziksel_kartlar.iter().chain(&self.sanal_kartlar) {
            kart.indirme_deger.set_text("—");
            kart.yukleme_deger.set_text("—");
        }
        self.grafikleri_ciz();
    }
}

fn kartlari_kur(
    kapsayici: &gtk::Box,
    adlar: &[String],
    baglam: &CizimBaglami,
    gecmis_sn: u64,
) -> Vec<ArayuzKarti> {
    while let Some(cocuk) = kapsayici.first_child() {
        kapsayici.remove(&cocuk);
    }
    let dil = baglam.dil;
    let m = metin(dil);
    let mut kartlar = Vec::with_capacity(adlar.len());

    for ad in adlar {
        let kart = kart_kutusu(None);

        let ust = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let ad_etiket = gtk::Label::new(None);
        ad_etiket.set_text(ad);
        ad_etiket.set_xalign(0.0);
        ad_etiket.set_hexpand(true);
        ad_etiket.set_ellipsize(pango::EllipsizeMode::End);
        ad_etiket.add_css_class("bolum-baslik");

        let tur_etiket = gtk::Label::new(None);
        tur_etiket.add_css_class("soluk-yazi");
        tur_etiket.set_valign(gtk::Align::Center);

        ust.append(&ad_etiket);
        ust.append(&tur_etiket);
        kart.append(&ust);

        let hiz_akis = gtk::FlowBox::new();
        hiz_akis.set_selection_mode(gtk::SelectionMode::None);
        hiz_akis.set_homogeneous(false);
        hiz_akis.set_column_spacing(24);
        hiz_akis.set_row_spacing(8);
        hiz_akis.set_min_children_per_line(1);
        hiz_akis.set_max_children_per_line(2);

        let (ind_kutu, indirme_deger) = hiz_gostergesi("nokta-okuma", m.ag_indirme);
        let (yuk_kutu, yukleme_deger) = hiz_gostergesi("nokta-yazma", m.ag_yukleme);
        hiz_akis.insert(&ind_kutu, -1);
        hiz_akis.insert(&yuk_kutu, -1);
        kart.append(&hiz_akis);

        let grafik_baslik = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let g_ad = gtk::Label::new(None);
        g_ad.set_text(m.ag_hiz_baslik);
        g_ad.set_xalign(0.0);
        g_ad.set_hexpand(true);
        g_ad.add_css_class("soluk-yazi");

        let g_pencere = gtk::Label::new(None);
        g_pencere.set_text(&pencere_suresi(gecmis_sn, dil));
        g_pencere.add_css_class("soluk-yazi");

        grafik_baslik.append(&g_ad);
        grafik_baslik.append(&g_pencere);
        kart.append(&grafik_baslik);

        let grafik = gtk::DrawingArea::new();
        grafik.set_content_height(120);
        grafik.set_hexpand(true);
        {
            let b = baglam.clone();
            let arayuz_adi = ad.clone();
            grafik.set_draw_func(move |_area, cr, w, h| {
                let palet = RenkPaleti::al(b.palet.get(), b.koyu.get());
                let Ok(gecmis) = b.gecmis.try_borrow() else {
                    return;
                };
                if let Some(ag) = gecmis.ag_gecmisi(&arayuz_adi) {
                    let en_buyuk = ag.indirme.en_buyuk().max(ag.yukleme.en_buyuk()) as f64;
                    let tavan_deger = (en_buyuk.max(100_000.0)) * 1.1;
                    let ayar = CizgiGrafikAyar::otomatik_buyuk(
                        100_000.0,
                        Some(hiz(tavan_deger as u64, b.dil)),
                    );
                    cizgi_grafik_ciz(
                        cr,
                        w,
                        h,
                        &[
                            (&ag.indirme, palet.disk_okuma),
                            (&ag.yukleme, palet.disk_yazma),
                        ],
                        &ayar,
                        &palet,
                    );
                }
            });
        }
        kart.append(&grafik);

        kapsayici.append(&kart);
        kartlar.push(ArayuzKarti {
            tur_etiket,
            indirme_deger,
            yukleme_deger,
            grafik,
        });
    }
    kartlar
}

fn arayuz_karti_guncelle(kart: &ArayuzKarti, a: &AgArayuzu, dil: Dil, m: &'static Metin) {
    let tur_yazi = match a.tur {
        AgTuru::Kablolu => m.ag_tur_kablolu,
        AgTuru::Kablosuz => m.ag_tur_kablosuz,
        AgTuru::Sanal => m.ag_tur_sanal,
    };
    kart.tur_etiket.set_text(tur_yazi);

    match a.indirme_bayt_sn {
        Some(v) => kart.indirme_deger.set_text(&hiz(v, dil)),
        None => kart.indirme_deger.set_text("—"),
    }
    match a.yukleme_bayt_sn {
        Some(v) => kart.yukleme_deger.set_text(&hiz(v, dil)),
        None => kart.yukleme_deger.set_text("—"),
    }
}

fn hiz_gostergesi(nokta_sinifi: &str, baslik: &str) -> (gtk::Box, gtk::Label) {
    let kutu = gtk::Box::new(gtk::Orientation::Vertical, 2);

    let ust = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    ust.set_valign(gtk::Align::Center);
    let nokta = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    nokta.add_css_class("renk-nokta");
    nokta.add_css_class(nokta_sinifi);
    nokta.set_valign(gtk::Align::Center);

    let ad = gtk::Label::new(None);
    ad.set_text(baslik);
    ad.add_css_class("soluk-yazi");

    ust.append(&nokta);
    ust.append(&ad);

    let deger = gtk::Label::new(None);
    deger.set_text("—");
    deger.set_xalign(0.0);
    deger.add_css_class("orta-deger");

    kutu.append(&ust);
    kutu.append(&deger);
    (kutu, deger)
}

/// 235 px kenar çubuğunda mini grafikle birlikte kesilmeden sığan ortak birimli kısa ağ özeti.
///
/// `bicim::hiz` ile aynı 1000 tabanlı birimi paylaşır; ör. `↓2,4 ↑0,5 MB/s`.
/// Küçük ama sıfırdan büyük hızlar yanıltıcı `0` yerine `<0,1` / `<0.1` yazılır.
pub fn ag_kenar_hiz_ozeti(indirme: u64, yukleme: u64, dil: Dil) -> String {
    let (bolen, birim, _) = hiz_birimi(indirme.max(yukleme));

    let parca = |ham: u64| -> String {
        if ham == 0 {
            return "0".to_owned();
        }
        if bolen <= 1.0 {
            return ham.to_string();
        }
        let v = ham as f64 / bolen;
        if v < 0.05 {
            match dil {
                Dil::Tr => "<0,1".to_owned(),
                Dil::En => "<0.1".to_owned(),
            }
        } else if v >= 99.95 {
            format!("{}", v.round() as u64)
        } else {
            ondalik(v, 1, dil)
        }
    };

    format!("↓{} ↑{} {birim}", parca(indirme), parca(yukleme))
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn ag_kenar_ozeti_ortak_birimle_kisa_ve_yaniltici_sifirsiz() {
        // 2,4 MB/s indirme + 487,5 KB/s yükleme (1000 tabanlı, bicim::hiz ile uyumlu)
        let ind = 2_400_000_u64;
        let yuk = 487_500_u64;
        assert_eq!(ag_kenar_hiz_ozeti(ind, yuk, Dil::Tr), "↓2,4 ↑0,5 MB/s");
        assert_eq!(ag_kenar_hiz_ozeti(ind, yuk, Dil::En), "↓2.4 ↑0.5 MB/s");

        // 10.000.000 B/sn için kenar ile sayfa aynı sayıyı gösterir
        assert_eq!(hiz(10_000_000, Dil::Tr), "10,0 MB/s");
        assert_eq!(ag_kenar_hiz_ozeti(10_000_000, 0, Dil::Tr), "↓10,0 ↑0 MB/s");
        assert_eq!(hiz(10_000_000, Dil::En), "10.0 MB/s");
        assert_eq!(ag_kenar_hiz_ozeti(10_000_000, 0, Dil::En), "↓10.0 ↑0 MB/s");

        // Büyük farkta küçük ama sıfır olmayan değer yanıltıcı 0,0 olmaz
        assert_eq!(
            ag_kenar_hiz_ozeti(50_000_000, 10_000, Dil::Tr),
            "↓50,0 ↑<0,1 MB/s"
        );
        assert_eq!(
            ag_kenar_hiz_ozeti(50_000_000, 10_000, Dil::En),
            "↓50.0 ↑<0.1 MB/s"
        );

        // Gerçek sıfırlar 0 kalır
        assert_eq!(ag_kenar_hiz_ozeti(0, 0, Dil::Tr), "↓0 ↑0 B/s");
        assert_eq!(ag_kenar_hiz_ozeti(150_000_000, 0, Dil::Tr), "↓150 ↑0 MB/s");
    }
}
