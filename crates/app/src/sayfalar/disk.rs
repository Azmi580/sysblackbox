//! Disk sayfası: her disk için okuma/yazma hız grafiği, meşguliyet, sıcaklık
//! ve bağlama noktası bazlı bölüm doluluk çubukları.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::mpsc::Receiver;

use gtk::{glib, pango};
use gtk::prelude::*;

use kaynaklar::disk_sagligi::DiskSagligi;
use ortak::ayar::Ayar;
use ortak::metin::{metin, Dil, Metin};
use ortak::olcum::{Bolum, Disk, Olcum};

use crate::bicim::{bayt, hiz, oran, pencere_suresi, sicaklik, temiz_sonlu, yuzde_tam};
use crate::disk_sagligi::{
    arka_plan_baslat as saglik_baslat, calisma_suresi_bicimle, demo_disk_sagligi, saglik_karari,
    DiskSaglikDeposu, DiskSagligiKolu, SaglikDurumu, SaglikYaniti,
};
use crate::gecmis::{EN_COK_BOLUM, EN_COK_DISK};
use crate::grafik::{bolumlu_cubuk_ciz, cizgi_grafik_ciz, CizgiGrafikAyar};
use crate::renk::{
    durum_sinifi_uygula, Durum, RenkPaleti, BOLUM_DOLULUK_KRITIK_YUZDE, BOLUM_DOLULUK_UYARI_YUZDE,
    DISK_MESGUL_KRITIK_YUZDE, DISK_MESGUL_UYARI_YUZDE, DISK_SICAKLIK_KRITIK_C,
    DISK_SICAKLIK_UYARI_C,
};
use crate::sayfalar::{
    kart_kutusu, sayfa_sarici, AnahtarDegerSatir, CizimBaglami, KenarGorsel, KenarOzet, Sayfa,
    SayfaGrubu,
};
use crate::veri::DemoKipi;

struct BolumSatiri {
    doluluk_yazi: gtk::Label,
    durum_yazi: gtk::Label,
    cubuk: gtk::DrawingArea,
    oran: Rc<Cell<f64>>,
    durum: Rc<Cell<Durum>>,
}

struct SaglikBolumu {
    sonuc_etiket: gtk::Label,
    ayrinti_kutu: gtk::Box,
    bozuk_sektor: AnahtarDegerSatir,
    calisma_suresi: AnahtarDegerSatir,
    smart_sicaklik: AnahtarDegerSatir,
    okunma_zamani: AnahtarDegerSatir,
}

struct DiskKarti {
    ad: String,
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
    saglik: SaglikBolumu,
}

pub struct DiskSayfasi {
    pub kok: gtk::ScrolledWindow,
    bos_durum: adw::StatusPage,
    kartlar_kutu: gtk::Box,
    disk_kimlikleri: Vec<String>,
    disk_kartlari: Vec<DiskKarti>,
    baglam: CizimBaglami,
    gecmis_sn: u64,
    demo: DemoKipi,
    saglik_depo: DiskSaglikDeposu,
    saglik_kol: Option<DiskSagligiKolu>,
    saglik_rx: Option<Receiver<SaglikYaniti>>,
}

impl DiskSayfasi {
    pub fn yeni(baglam: CizimBaglami, ayar: &Ayar, demo: DemoKipi) -> Self {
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

        let (saglik_kol, saglik_rx) = if demo.etkin() {
            (None, None)
        } else {
            match saglik_baslat() {
                Ok((k, rx)) => (Some(k), Some(rx)),
                Err(_) => (None, None),
            }
        };

        Self {
            kok,
            bos_durum,
            kartlar_kutu,
            disk_kimlikleri: Vec::new(),
            disk_kartlari: Vec::new(),
            baglam,
            gecmis_sn: ayar.gecmis_sn,
            demo,
            saglik_depo: DiskSaglikDeposu::yeni(),
            saglik_kol,
            saglik_rx,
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

        let diskler_degisti = adet != self.disk_kimlikleri.len()
            || !diskler[..adet]
                .iter()
                .zip(&self.disk_kimlikleri)
                .all(|(d, ad)| d.ad == *ad);
        if diskler_degisti {
            let yeni_kimlikler: Vec<String> =
                diskler[..adet].iter().map(|d| d.ad.clone()).collect();
            self.kartlari_kur(&yeni_kimlikler);
            if self.saglik_depo.disk_listesi_guncelle(&yeni_kimlikler) {
                let nesil = self.saglik_depo.nesil();
                if self.demo.etkin() {
                    let sorun = matches!(self.demo, DemoKipi::Sorun);
                    for ad in &yeni_kimlikler {
                        let s = demo_disk_sagligi(ad, sorun);
                        self.saglik_depo.sonucu_uygula(nesil, ad, s);
                    }
                } else if let Some(ref kol) = self.saglik_kol {
                    kol.diskleri_bildir(nesil, yeni_kimlikler);
                }
            }
            self.tum_sagliklari_yansit();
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
            ad_etiket.set_ellipsize(pango::EllipsizeMode::End);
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
            // Anlık hız ve meşguliyet satırı (dar pencerede alt satıra akar)
            let hiz_satir = gtk::FlowBox::new();
            hiz_satir.set_selection_mode(gtk::SelectionMode::None);
            hiz_satir.set_homogeneous(false);
            hiz_satir.set_column_spacing(20);
            hiz_satir.set_row_spacing(8);
            hiz_satir.set_min_children_per_line(1);
            hiz_satir.set_max_children_per_line(3);

            let (okuma_kutu, okuma_deger) = hiz_gostergesi("nokta-okuma", m.disk_okuma);
            let (yazma_kutu, yazma_deger) = hiz_gostergesi("nokta-yazma", m.disk_yazma);

            let mesgul_kutu = gtk::Box::new(gtk::Orientation::Vertical, 2);
            let mesgul_ad = gtk::Label::new(None);
            mesgul_ad.set_text(m.disk_mesguliyet);
            mesgul_ad.set_xalign(0.0);
            mesgul_ad.add_css_class("soluk-yazi");
            let mesgul_deger = gtk::Label::new(None);
            mesgul_deger.set_text("—");
            mesgul_deger.set_xalign(0.0);
            mesgul_deger.add_css_class("orta-deger");
            mesgul_kutu.append(&mesgul_ad);
            mesgul_kutu.append(&mesgul_deger);

            hiz_satir.insert(&okuma_kutu, -1);
            hiz_satir.insert(&yazma_kutu, -1);
            hiz_satir.insert(&mesgul_kutu, -1);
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
                        let tavan_deger = (en_buyuk.max(1_000_000.0)) * 1.1;
                        let ayar = CizgiGrafikAyar::otomatik_buyuk(
                            1_000_000.0,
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

            // Sağlık bölümü (Bölümler'den sonra)
            let (saglik_kutu, saglik) = saglik_bolumu_kur(m);
            kart.append(&saglik_kutu);

            self.kartlar_kutu.append(&kart);
            self.disk_kartlari.push(DiskKarti {
                ad: ad.clone(),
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
                saglik,
            });
        }
    }

    fn tum_sagliklari_yansit(&self) {
        let dil = self.baglam.dil;
        let m = metin(dil);
        for kart in &self.disk_kartlari {
            let durum = self.saglik_depo.durum(&kart.ad);
            saglik_bolumu_guncelle(&kart.saglik, &kart.ad, durum, dil, m);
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
            let ayar = CizgiGrafikAyar::mini_otomatik(1_000_000.0);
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

    fn goster(&mut self) {
        if let Some(ref kol) = self.saglik_kol {
            kol.gorunurluk_ayarla(true);
        }
    }

    fn gizle(&mut self) {
        if let Some(ref kol) = self.saglik_kol {
            kol.gorunurluk_ayarla(false);
        }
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

    fn periyodik_isle(&mut self) -> Option<KenarOzet> {
        let mut guncellendi = false;
        if let Some(ref rx) = self.saglik_rx {
            while let Ok(yanit) = rx.try_recv() {
                if self
                    .saglik_depo
                    .sonucu_uygula(yanit.nesil, &yanit.ad, yanit.sonuc)
                {
                    guncellendi = true;
                }
            }
        }
        if guncellendi {
            self.tum_sagliklari_yansit();
        }
        None
    }

    fn kapat(&mut self) {
        if let Some(kol) = self.saglik_kol.take() {
            kol.kapat();
        }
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

fn saglik_bolumu_kur(m: &'static Metin) -> (gtk::Box, SaglikBolumu) {
    let kutu = gtk::Box::new(gtk::Orientation::Vertical, 8);
    kutu.set_margin_top(6);
    kutu.append(&gtk::Separator::new(gtk::Orientation::Horizontal));

    let baslik = gtk::Label::new(None);
    baslik.set_text(m.disk_saglik_baslik);
    baslik.set_xalign(0.0);
    baslik.add_css_class("kart-baslik");
    kutu.append(&baslik);

    let sonuc_etiket = gtk::Label::new(None);
    sonuc_etiket.set_text(m.disk_saglik_okunuyor);
    sonuc_etiket.set_xalign(0.0);
    sonuc_etiket.set_wrap(true);
    sonuc_etiket.add_css_class("soluk-yazi");
    kutu.append(&sonuc_etiket);

    let ayrinti_kutu = gtk::Box::new(gtk::Orientation::Vertical, 4);
    ayrinti_kutu.set_visible(false);

    let bozuk_sektor = AnahtarDegerSatir::yeni(m.disk_saglik_bozuk_sektor);
    let calisma_suresi = AnahtarDegerSatir::yeni(m.disk_saglik_calisma_suresi);
    let smart_sicaklik = AnahtarDegerSatir::yeni(m.disk_saglik_smart_sicaklik);
    let okunma_zamani = AnahtarDegerSatir::yeni(m.disk_saglik_okunma_zamani);

    ayrinti_kutu.append(&bozuk_sektor.kutu);
    ayrinti_kutu.append(&calisma_suresi.kutu);
    ayrinti_kutu.append(&smart_sicaklik.kutu);
    ayrinti_kutu.append(&okunma_zamani.kutu);
    kutu.append(&ayrinti_kutu);

    (
        kutu,
        SaglikBolumu {
            sonuc_etiket,
            ayrinti_kutu,
            bozuk_sektor,
            calisma_suresi,
            smart_sicaklik,
            okunma_zamani,
        },
    )
}

fn saglik_bolumu_guncelle(
    b: &SaglikBolumu,
    disk_adi: &str,
    durum: &SaglikDurumu,
    dil: Dil,
    m: &'static Metin,
) {
    let karar = saglik_karari(disk_adi, durum);
    b.sonuc_etiket.set_text(&karar.cumle(m));

    for sinif in ["durum-normal", "durum-uyari", "durum-kritik", "soluk-yazi"] {
        b.sonuc_etiket.remove_css_class(sinif);
    }
    match karar.onem() {
        Some(onem) => durum_sinifi_uygula(&b.sonuc_etiket, onem),
        None => b.sonuc_etiket.add_css_class("soluk-yazi"),
    }

    let SaglikDurumu::Sonuc(Ok(DiskSagligi::Smart(smart))) = durum else {
        b.ayrinti_kutu.set_visible(false);
        return;
    };
    if !smart.acik || smart.okunma_sn.is_none() {
        b.ayrinti_kutu.set_visible(false);
        return;
    }

    let mut herhangi_var = false;
    match smart.bozuk_sektor {
        Some(n) => {
            b.bozuk_sektor.ayarla(&n.to_string());
            herhangi_var = true;
        }
        None => b.bozuk_sektor.gizle(),
    }
    match smart.calisma_sn {
        Some(sn) => {
            b.calisma_suresi.ayarla(&calisma_suresi_bicimle(sn, m));
            herhangi_var = true;
        }
        None => b.calisma_suresi.gizle(),
    }
    match smart.sicaklik_c.and_then(temiz_sonlu) {
        Some(s) => {
            b.smart_sicaklik.ayarla(&sicaklik(s));
            herhangi_var = true;
        }
        None => b.smart_sicaklik.gizle(),
    }
    match smart.okunma_sn {
        Some(sn) => {
            b.okunma_zamani.ayarla(&okunma_zamani_bicimle(sn, dil, m));
            herhangi_var = true;
        }
        None => b.okunma_zamani.gizle(),
    }
    b.ayrinti_kutu.set_visible(herhangi_var);
}

fn okunma_zamani_bicimle(unix_sn: u64, dil: Dil, m: &'static Metin) -> String {
    let Ok(dt) = glib::DateTime::from_unix_local(unix_sn as i64) else {
        return "—".to_owned();
    };
    let ay_i = (dt.month() - 1).clamp(0, 11) as usize;
    let ay = m.gecmis_aylar.split(',').nth(ay_i).unwrap_or("");
    let saat = format!("{:02}:{:02}", dt.hour(), dt.minute());
    match dil {
        Dil::Tr => format!("{} {ay} {saat}", dt.day_of_month()),
        Dil::En => format!("{ay} {} {saat}", dt.day_of_month()),
    }
}
