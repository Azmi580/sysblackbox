//! Disk sayfası: her disk için okuma/yazma hız grafiği, meşguliyet, sıcaklık
//! ve bağlama noktası bazlı bölüm doluluk çubukları.

use std::cell::Cell;
use std::rc::Rc;

use gtk::pango;
use gtk::prelude::*;

use ortak::ayar::Ayar;
use ortak::metin::metin;
use ortak::olcum::{Bolum, Disk, Olcum};

use crate::bicim::{bayt, hiz, oran, pencere_suresi, sicaklik, temiz_sonlu, yuzde_tam};
use crate::gecmis::{EN_COK_BOLUM, EN_COK_DISK};
use crate::grafik::{bolumlu_cubuk_ciz, cizgi_grafik_ciz, CizgiGrafikAyar};
use crate::renk::{
    durum_sinifi_uygula, Durum, RenkPaleti, BOLUM_DOLULUK_KRITIK_YUZDE, BOLUM_DOLULUK_UYARI_YUZDE,
    DISK_MESGUL_KRITIK_YUZDE, DISK_MESGUL_UYARI_YUZDE, DISK_SICAKLIK_KRITIK_C,
    DISK_SICAKLIK_UYARI_C,
};
use crate::sayfalar::{
    kart_kutusu, sayfa_sarici, CizimBaglami, KenarGorsel, KenarOzet, Sayfa, SayfaGrubu,
};

struct BolumSatiri {
    doluluk_yazi: gtk::Label,
    durum_yazi: gtk::Label,
    cubuk: gtk::DrawingArea,
    oran: Rc<Cell<f64>>,
    durum: Rc<Cell<Durum>>,
}

struct DiskKarti {
    model_etiket: gtk::Label,
    boyut_etiket: gtk::Label,
    sicaklik_etiket: gtk::Label,
    okuma_deger: gtk::Label,
    yazma_deger: gtk::Label,
    mesgul_deger: gtk::Label,
    grafik: gtk::DrawingArea,
    bolumler_kutu: gtk::Box,
    bolum_kimlikleri: Vec<(String, String)>,
    bolum_satirlari: Vec<BolumSatiri>,
}

pub struct DiskSayfasi {
    pub kok: gtk::ScrolledWindow,
    bos_durum: adw::StatusPage,
    kartlar_kutu: gtk::Box,
    disk_kimlikleri: Vec<String>,
    disk_kartlari: Vec<DiskKarti>,
    baglam: CizimBaglami,
    gecmis_sn: u64,
}

impl DiskSayfasi {
    pub fn yeni(baglam: CizimBaglami, ayar: &Ayar) -> Self {
        let m = metin(baglam.dil);
        let icerik = gtk::Box::new(gtk::Orientation::Vertical, 16);

        let bos_durum = adw::StatusPage::builder()
            .icon_name("drive-harddisk-symbolic")
            .title(m.disk_yok_baslik)
            .description(m.disk_yok_aciklama)
            .vexpand(true)
            .build();

        let kartlar_kutu = gtk::Box::new(gtk::Orientation::Vertical, 16);
        kartlar_kutu.set_visible(false);

        icerik.append(&bos_durum);
        icerik.append(&kartlar_kutu);

        let kok = sayfa_sarici(&icerik);

        Self {
            kok,
            bos_durum,
            kartlar_kutu,
            disk_kimlikleri: Vec::new(),
            disk_kartlari: Vec::new(),
            baglam,
            gecmis_sn: ayar.gecmis_sn,
        }
    }

    pub fn guncelle(&mut self, diskler: &[Disk]) {
        let adet = diskler.len().min(EN_COK_DISK);
        if adet == 0 {
            self.bos_durum.set_visible(true);
            self.kartlar_kutu.set_visible(false);
            return;
        }

        self.bos_durum.set_visible(false);
        self.kartlar_kutu.set_visible(true);

        let yeni_kimlikler: Vec<String> = diskler[..adet].iter().map(|d| d.ad.clone()).collect();
        if self.disk_kimlikleri != yeni_kimlikler {
            self.kartlari_kur(&yeni_kimlikler);
        }

        let dil = self.baglam.dil;
        let m = metin(dil);
        for (kart, disk) in self.disk_kartlari.iter_mut().zip(&diskler[..adet]) {
            let model = disk.model.trim();
            if model.is_empty() {
                kart.model_etiket.set_visible(false);
            } else {
                kart.model_etiket.set_text(model);
                kart.model_etiket.set_visible(true);
            }

            if disk.boyut > 0 {
                kart.boyut_etiket.set_text(&bayt(disk.boyut, dil));
                kart.boyut_etiket.set_visible(true);
            } else {
                kart.boyut_etiket.set_visible(false);
            }

            match disk.sicaklik_c.and_then(temiz_sonlu) {
                Some(s) => {
                    let d = Durum::esikten(s as f64, DISK_SICAKLIK_UYARI_C, DISK_SICAKLIK_KRITIK_C);
                    let metin_s = match d {
                        Durum::Normal => sicaklik(s),
                        _ => format!("{} ({})", sicaklik(s), d.yazi(m)),
                    };
                    kart.sicaklik_etiket.set_text(&metin_s);
                    durum_sinifi_uygula(&kart.sicaklik_etiket, d);
                    kart.sicaklik_etiket.set_visible(true);
                }
                None => kart.sicaklik_etiket.set_visible(false),
            }

            kart.okuma_deger.set_text(&hiz(disk.okuma_bayt_sn, dil));
            kart.yazma_deger.set_text(&hiz(disk.yazma_bayt_sn, dil));

            let mesgul_durum = Durum::esikten(
                disk.mesgul_yuzde as f64,
                DISK_MESGUL_UYARI_YUZDE,
                DISK_MESGUL_KRITIK_YUZDE,
            );
            let mesgul_metin = match mesgul_durum {
                Durum::Normal => yuzde_tam(disk.mesgul_yuzde, dil),
                _ => format!(
                    "{} ({})",
                    yuzde_tam(disk.mesgul_yuzde, dil),
                    mesgul_durum.yazi(m)
                ),
            };
            kart.mesgul_deger.set_text(&mesgul_metin);
            durum_sinifi_uygula(&kart.mesgul_deger, mesgul_durum);

            // Bölümler
            let bolum_adet = disk.bolumler.len().min(EN_COK_BOLUM);
            if bolum_adet == 0 {
                kart.bolumler_kutu.set_visible(false);
            } else {
                kart.bolumler_kutu.set_visible(true);
                kart.bolumleri_guncelle(&disk.bolumler[..bolum_adet], &self.baglam);
            }
        }

        self.grafikleri_ciz();
    }

    fn kartlari_kur(&mut self, kimlikler: &[String]) {
        while let Some(cocuk) = self.kartlar_kutu.first_child() {
            self.kartlar_kutu.remove(&cocuk);
        }
        self.disk_kartlari.clear();
        self.disk_kimlikleri = kimlikler.to_vec();

        for (indeks, ad) in kimlikler.iter().enumerate() {
            let kart = kart_kutusu(None);

            // Üst satır: aygıt adı, model, boyut, sıcaklık
            let ust = gtk::Box::new(gtk::Orientation::Horizontal, 10);

            let sol_baslik = gtk::Box::new(gtk::Orientation::Vertical, 2);
            sol_baslik.set_hexpand(true);

            let ad_satir = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            let ad_etiket = gtk::Label::new(None);
            ad_etiket.set_text(ad);
            ad_etiket.set_xalign(0.0);
            ad_etiket.add_css_class("bolum-baslik");

            let boyut_etiket = gtk::Label::new(None);
            boyut_etiket.add_css_class("soluk-yazi");
            boyut_etiket.add_css_class("sayisal");

            ad_satir.append(&ad_etiket);
            ad_satir.append(&boyut_etiket);

            let model_etiket = gtk::Label::new(None);
            model_etiket.set_xalign(0.0);
            model_etiket.set_ellipsize(pango::EllipsizeMode::End);
            model_etiket.add_css_class("soluk-yazi");

            sol_baslik.append(&ad_satir);
            sol_baslik.append(&model_etiket);

            let sicaklik_etiket = gtk::Label::new(None);
            sicaklik_etiket.add_css_class("durum-rozet");
            sicaklik_etiket.add_css_class("sayisal");
            sicaklik_etiket.set_valign(gtk::Align::Center);
            sicaklik_etiket.set_visible(false);

            ust.append(&sol_baslik);
            ust.append(&sicaklik_etiket);
            kart.append(&ust);

            let dil = self.baglam.dil;
            let m = metin(dil);
            // Anlık hız ve meşguliyet satırı
            let hiz_satir = gtk::Box::new(gtk::Orientation::Horizontal, 20);

            let (okuma_kutu, okuma_deger) = hiz_gostergesi("nokta-okuma", m.disk_okuma);
            let (yazma_kutu, yazma_deger) = hiz_gostergesi("nokta-yazma", m.disk_yazma);

            let mesgul_kutu = gtk::Box::new(gtk::Orientation::Vertical, 2);
            mesgul_kutu.set_hexpand(true);
            mesgul_kutu.set_halign(gtk::Align::End);
            let mesgul_ad = gtk::Label::new(None);
            mesgul_ad.set_text(m.disk_mesguliyet);
            mesgul_ad.set_xalign(1.0);
            mesgul_ad.add_css_class("soluk-yazi");
            let mesgul_deger = gtk::Label::new(None);
            mesgul_deger.set_text("—");
            mesgul_deger.set_xalign(1.0);
            mesgul_deger.add_css_class("orta-deger");
            mesgul_kutu.append(&mesgul_ad);
            mesgul_kutu.append(&mesgul_deger);

            hiz_satir.append(&okuma_kutu);
            hiz_satir.append(&yazma_kutu);
            hiz_satir.append(&mesgul_kutu);
            kart.append(&hiz_satir);

            // Grafik başlığı
            let grafik_baslik = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            let g_ad = gtk::Label::new(None);
            g_ad.set_text(m.disk_hiz_baslik);
            g_ad.set_xalign(0.0);
            g_ad.set_hexpand(true);
            g_ad.add_css_class("soluk-yazi");
            let g_pencere = gtk::Label::new(None);
            g_pencere.set_text(&pencere_suresi(self.gecmis_sn, dil));
            g_pencere.add_css_class("soluk-yazi");
            grafik_baslik.append(&g_ad);
            grafik_baslik.append(&g_pencere);
            kart.append(&grafik_baslik);

            // Okuma/Yazma hız grafiği
            let grafik = gtk::DrawingArea::new();
            grafik.set_content_height(120);
            grafik.set_hexpand(true);
            {
                let b = self.baglam.clone();
                grafik.set_draw_func(move |_area, cr, w, h| {
                    let palet = RenkPaleti::al(b.palet.get(), b.koyu.get());
                    let gecmis = b.gecmis.borrow();
                    if let Some(dg) = gecmis.disk_gecmisi(indeks) {
                        let en_buyuk = dg.okuma.en_buyuk().max(dg.yazma.en_buyuk()) as f64;
                        let tavan_deger = (en_buyuk.max(1024.0 * 1024.0)) * 1.1;
                        let ayar = CizgiGrafikAyar::otomatik_buyuk(
                            1024.0 * 1024.0,
                            Some(hiz(tavan_deger as u64, b.dil)),
                        );
                        cizgi_grafik_ciz(
                            cr,
                            w,
                            h,
                            &[(&dg.okuma, palet.disk_okuma), (&dg.yazma, palet.disk_yazma)],
                            &ayar,
                            &palet,
                        );
                    }
                });
            }
            kart.append(&grafik);

            // Bölümler konteyneri
            let bolumler_kutu = gtk::Box::new(gtk::Orientation::Vertical, 10);
            bolumler_kutu.set_margin_top(6);
            bolumler_kutu.set_visible(false);
            kart.append(&bolumler_kutu);

            self.kartlar_kutu.append(&kart);
            self.disk_kartlari.push(DiskKarti {
                model_etiket,
                boyut_etiket,
                sicaklik_etiket,
                okuma_deger,
                yazma_deger,
                mesgul_deger,
                grafik,
                bolumler_kutu,
                bolum_kimlikleri: Vec::new(),
                bolum_satirlari: Vec::new(),
            });
        }
    }

    pub fn temizle(&self) {
        for kart in &self.disk_kartlari {
            kart.okuma_deger.set_text("—");
            kart.yazma_deger.set_text("—");
            kart.mesgul_deger.set_text("—");
            kart.sicaklik_etiket.set_text("—");
            for bolum in &kart.bolum_satirlari {
                bolum.oran.set(0.0);
                bolum.durum.set(Durum::Normal);
                bolum.doluluk_yazi.set_text("—");
                bolum.durum_yazi.set_visible(false);
            }
        }
        self.grafikleri_ciz();
    }

    pub fn grafikleri_ciz(&self) {
        for kart in &self.disk_kartlari {
            kart.grafik.queue_draw();
            for bolum in &kart.bolum_satirlari {
                bolum.cubuk.queue_draw();
            }
        }
    }
}

impl Sayfa for DiskSayfasi {
    fn kimlik(&self) -> &'static str {
        "disk"
    }

    fn baslik(&self) -> &'static str {
        metin(self.baglam.dil).sayfa_disk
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
            let ayar = CizgiGrafikAyar::mini_otomatik(1024.0 * 1024.0);
            cizgi_grafik_ciz(
                cr,
                w,
                h,
                &[(&gecmis.disk_toplam_hiz, palet.disk_okuma)],
                &ayar,
                &palet,
            );
        });
        KenarGorsel::MiniGrafik(grafik)
    }

    fn kenar_ozeti(&self, olcum: &Olcum, _ayar: &Ayar) -> Option<KenarOzet> {
        let dil = self.baglam.dil;
        let m = metin(dil);
        let metin_s = if olcum.diskler.is_empty() {
            m.durum_yok.to_owned()
        } else {
            let toplam_hiz: u64 = olcum.diskler.iter().fold(0_u64, |acc, d| {
                acc.saturating_add(d.okuma_bayt_sn)
                    .saturating_add(d.yazma_bayt_sn)
            });
            hiz(toplam_hiz, dil)
        };
        Some(KenarOzet {
            metin: metin_s,
            durum: None,
        })
    }

    fn guncelle(&mut self, olcum: &Olcum, _ayar: &Ayar) {
        DiskSayfasi::guncelle(self, &olcum.diskler);
    }

    fn ciz(&self) {
        self.grafikleri_ciz();
    }

    fn temizle(&mut self) {
        DiskSayfasi::temizle(self);
    }
}

impl DiskKarti {
    fn bolumleri_guncelle(&mut self, bolumler: &[Bolum], baglam: &CizimBaglami) {
        let yeni_kimlikler: Vec<(String, String)> = bolumler
            .iter()
            .map(|b| (b.baglama_noktasi.clone(), b.dosya_sistemi.clone()))
            .collect();

        if self.bolum_kimlikleri != yeni_kimlikler {
            while let Some(cocuk) = self.bolumler_kutu.first_child() {
                self.bolumler_kutu.remove(&cocuk);
            }
            self.bolum_satirlari.clear();
            self.bolum_kimlikleri = yeni_kimlikler;

            let baslik = gtk::Label::new(None);
            baslik.set_text(metin(baglam.dil).disk_bolumler);
            baslik.set_xalign(0.0);
            baslik.add_css_class("kart-baslik");
            self.bolumler_kutu.append(&baslik);

            for (baglama, fs) in &self.bolum_kimlikleri {
                let satir = gtk::Box::new(gtk::Orientation::Vertical, 4);

                let ust = gtk::Box::new(gtk::Orientation::Horizontal, 8);
                let baglama_etiket = gtk::Label::new(None);
                let etiket_metni = if fs.trim().is_empty() {
                    baglama.clone()
                } else {
                    format!("{baglama} ({fs})")
                };
                baglama_etiket.set_text(&etiket_metni);
                baglama_etiket.set_xalign(0.0);
                baglama_etiket.set_hexpand(true);
                baglama_etiket.set_ellipsize(pango::EllipsizeMode::End);

                let doluluk_yazi = gtk::Label::new(None);
                doluluk_yazi.set_text("—");
                doluluk_yazi.add_css_class("sayisal");
                doluluk_yazi.add_css_class("soluk-yazi");

                let durum_yazi = gtk::Label::new(None);
                durum_yazi.add_css_class("durum-rozet");
                durum_yazi.set_visible(false);

                ust.append(&baglama_etiket);
                ust.append(&doluluk_yazi);
                ust.append(&durum_yazi);

                let oran_hucre = Rc::new(Cell::new(0.0_f64));
                let durum_hucre = Rc::new(Cell::new(Durum::Normal));

                let cubuk = gtk::DrawingArea::new();
                cubuk.set_content_height(10);
                cubuk.set_hexpand(true);
                {
                    let b = baglam.clone();
                    let o = oran_hucre.clone();
                    let d = durum_hucre.clone();
                    cubuk.set_draw_func(move |_area, cr, w, h| {
                        let palet = RenkPaleti::al(b.palet.get(), b.koyu.get());
                        let renk = match d.get() {
                            Durum::Normal => palet.disk_okuma,
                            Durum::Uyari => palet.uyari,
                            Durum::Kritik => palet.kritik,
                        };
                        bolumlu_cubuk_ciz(cr, w, h, &[(o.get(), renk)], palet.cubuk_arka);
                    });
                }

                satir.append(&ust);
                satir.append(&cubuk);
                self.bolumler_kutu.append(&satir);

                self.bolum_satirlari.push(BolumSatiri {
                    doluluk_yazi,
                    durum_yazi,
                    cubuk,
                    oran: oran_hucre,
                    durum: durum_hucre,
                });
            }
        }

        let dil = baglam.dil;
        let m = metin(dil);
        for (satir, bolum) in self.bolum_satirlari.iter().zip(bolumler) {
            let o = oran(bolum.kullanilan, bolum.toplam);
            let yuzde = (o * 100.0) as f32;
            let d = Durum::esikten(
                yuzde as f64,
                BOLUM_DOLULUK_UYARI_YUZDE,
                BOLUM_DOLULUK_KRITIK_YUZDE,
            );

            satir.oran.set(o);
            satir.durum.set(d);
            satir.doluluk_yazi.set_text(&format!(
                "{} / {} ({})",
                bayt(bolum.kullanilan, dil),
                bayt(bolum.toplam, dil),
                yuzde_tam(yuzde, dil),
            ));

            if d == Durum::Normal {
                satir.durum_yazi.set_visible(false);
            } else {
                satir.durum_yazi.set_text(d.yazi(m));
                durum_sinifi_uygula(&satir.durum_yazi, d);
                satir.durum_yazi.set_visible(true);
            }
        }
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
