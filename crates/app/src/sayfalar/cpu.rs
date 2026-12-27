//! İşlemci sayfası: toplam kullanım, sıcaklık, güç, yük ortalaması, açık kalma süresi,
//! büyük geçmiş grafiği ve her mantıksal çekirdek için ayrı mini grafikli kutucuklar.

use gtk::pango;
use gtk::prelude::*;

use ortak::ayar::Ayar;
use ortak::metin::{doldur, metin, Metin};
use ortak::olcum::{AjanSatiri, Cpu, Fan, Olcum};

use crate::bicim::{frekans_ghz, ondalik, pencere_suresi, sicaklik, sure, temiz_sonlu, watt, yuzde_tam};
use crate::gecmis::EN_COK_CEKIRDEK;
use crate::grafik::{cizgi_grafik_ciz, CizgiGrafikAyar};
use crate::renk::{durum_sinifi_uygula, Durum, RenkPaleti};
use crate::sayfalar::{
    flow_oge_gorunurlugu, kart_kutusu, sayfa_sarici, AnahtarDegerSatir, CizimBaglami, DurumRozet,
    KenarGorsel, KenarOzet, MetrikBlok, Sayfa, SayfaGrubu,
};

/// Fan devrini dile uygun biçimler (`0` ise "Duruyor" / "Stopped").
pub fn fan_devir_bicimle(devir: u32, m: &'static Metin) -> String {
    if devir == 0 {
        m.cpu_fan_duruyor.to_owned()
    } else {
        doldur(m.cpu_fan_devir, &[("devir", &devir.to_string())])
    }
}

/// Fan etiketini döndürür; etiket yoksa sıra numarasına göre `"Fan N"` üretir.
pub fn fan_adi_bicimle(fan: &Fan, sira: usize, m: &'static Metin) -> String {
    if let Some(et) = fan.etiket.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        et.to_owned()
    } else {
        let no = if fan.no > 0 {
            fan.no
        } else {
            (sira + 1) as u32
        };
        doldur(m.cpu_fan_varsayilan_ad, &[("no", &no.to_string())])
    }
}

struct CekirdekKutu {
    yuzde: gtk::Label,
    frekans: gtk::Label,
    sicaklik: gtk::Label,
    grafik: gtk::DrawingArea,
}

pub struct CpuSayfasi {
    pub kok: gtk::ScrolledWindow,
    model_etiket: gtk::Label,
    toplam_yuzde: gtk::Label,
    durum_rozet: DurumRozet,
    sicaklik_blok: MetrikBlok,
    guc_blok: MetrikBlok,
    yuk_blok: MetrikBlok,
    acik_kalma_blok: MetrikBlok,
    ana_grafik: gtk::DrawingArea,
    cekirdek_baslik_sayi: gtk::Label,
    cekirdek_izgara: gtk::FlowBox,
    cekirdek_kimlikleri: Vec<u32>,
    cekirdek_kutulari: Vec<CekirdekKutu>,
    fan_kart: gtk::Box,
    fan_liste_kutu: gtk::Box,
    fan_kimlikleri: Vec<(String, u32, Option<String>)>,
    fan_satirlari: Vec<AnahtarDegerSatir>,
    baglam: CizimBaglami,
}

impl CpuSayfasi {
    pub fn yeni(baglam: CizimBaglami, ayar: &Ayar) -> Self {
        let dil = baglam.dil;
        let m = metin(dil);
        let icerik = gtk::Box::new(gtk::Orientation::Vertical, 16);

        // Üst özet kartı
        let ust_kart = kart_kutusu(None);

        let baslik_satir = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        let model_etiket = gtk::Label::new(None);
        model_etiket.set_text(m.sayfa_cpu);
        model_etiket.set_xalign(0.0);
        model_etiket.set_hexpand(true);
        model_etiket.set_ellipsize(pango::EllipsizeMode::End);
        model_etiket.add_css_class("bolum-baslik");

        let durum_rozet = DurumRozet::yeni(dil);
        baslik_satir.append(&model_etiket);
        baslik_satir.append(&durum_rozet.etiket);
        ust_kart.append(&baslik_satir);

        // Büyük yüzde + metrikler (genişte yan yana, 360 px'te alt alta akar)
        let metrik_satir = gtk::FlowBox::new();
        metrik_satir.set_selection_mode(gtk::SelectionMode::None);
        metrik_satir.set_homogeneous(false);
        metrik_satir.set_column_spacing(20);
        metrik_satir.set_row_spacing(8);
        metrik_satir.set_min_children_per_line(1);
        metrik_satir.set_max_children_per_line(5);
        metrik_satir.set_margin_top(4);
        metrik_satir.set_margin_bottom(4);

        let toplam_yuzde = gtk::Label::new(None);
        toplam_yuzde.set_text("—");
        toplam_yuzde.set_xalign(0.0);
        toplam_yuzde.set_valign(gtk::Align::Center);
        toplam_yuzde.add_css_class("buyuk-yuzde");
        metrik_satir.insert(&toplam_yuzde, -1);

        let sicaklik_blok = MetrikBlok::yeni(m.cpu_sicaklik);
        let guc_blok = MetrikBlok::yeni(m.cpu_guc);
        let yuk_blok = MetrikBlok::yeni(m.cpu_yuk_ortalamasi);
        let acik_kalma_blok = MetrikBlok::yeni(m.cpu_acik_kalma);

        metrik_satir.insert(&sicaklik_blok.kutu, -1);
        metrik_satir.insert(&guc_blok.kutu, -1);
        metrik_satir.insert(&yuk_blok.kutu, -1);
        metrik_satir.insert(&acik_kalma_blok.kutu, -1);

        ust_kart.append(&metrik_satir);

        // Grafik başlığı
        let grafik_baslik = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let grafik_ad = gtk::Label::new(None);
        grafik_ad.set_text(m.cpu_kullanim_gecmisi);
        grafik_ad.set_xalign(0.0);
        grafik_ad.set_hexpand(true);
        grafik_ad.add_css_class("soluk-yazi");

        let pencere_etiket = gtk::Label::new(None);
        pencere_etiket.set_text(&pencere_suresi(ayar.gecmis_sn, dil));
        pencere_etiket.add_css_class("soluk-yazi");

        grafik_baslik.append(&grafik_ad);
        grafik_baslik.append(&pencere_etiket);
        ust_kart.append(&grafik_baslik);

        // Büyük geçmiş grafiği
        let ana_grafik = gtk::DrawingArea::new();
        ana_grafik.set_content_height(160);
        ana_grafik.set_hexpand(true);
        {
            let b = baglam.clone();
            ana_grafik.set_draw_func(move |_area, cr, w, h| {
                let palet = RenkPaleti::al(b.palet.get(), b.koyu.get());
                let gecmis = b.gecmis.borrow();
                let grafik_ayar = CizgiGrafikAyar::yuzde_buyuk(b.dil);
                cizgi_grafik_ciz(cr, w, h, &[(&gecmis.cpu_toplam, palet.cpu)], &grafik_ayar, &palet);
            });
        }
        ust_kart.append(&ana_grafik);
        icerik.append(&ust_kart);

        // Çekirdekler bölümü
        let cekirdek_baslik_satir = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let cekirdek_baslik = gtk::Label::new(None);
        cekirdek_baslik.set_text(m.cpu_mantiksal_cekirdekler);
        cekirdek_baslik.set_xalign(0.0);
        cekirdek_baslik.set_hexpand(true);
        cekirdek_baslik.add_css_class("bolum-baslik");

        let cekirdek_baslik_sayi = gtk::Label::new(None);
        cekirdek_baslik_sayi.set_text("");
        cekirdek_baslik_sayi.add_css_class("soluk-yazi");

        cekirdek_baslik_satir.append(&cekirdek_baslik);
        cekirdek_baslik_satir.append(&cekirdek_baslik_sayi);
        icerik.append(&cekirdek_baslik_satir);

        let cekirdek_izgara = gtk::FlowBox::new();
        cekirdek_izgara.set_homogeneous(true);
        cekirdek_izgara.set_selection_mode(gtk::SelectionMode::None);
        cekirdek_izgara.set_column_spacing(8);
        cekirdek_izgara.set_row_spacing(8);
        cekirdek_izgara.set_min_children_per_line(1);
        cekirdek_izgara.set_max_children_per_line(8);
        icerik.append(&cekirdek_izgara);

        // Fanlar kartı (fan algılayıcısı yoksa gizli)
        let fan_kart = kart_kutusu(Some(m.cpu_fanlar_baslik));
        let fan_liste_kutu = gtk::Box::new(gtk::Orientation::Vertical, 6);
        fan_kart.append(&fan_liste_kutu);
        fan_kart.set_visible(false);
        icerik.append(&fan_kart);

        let kok = sayfa_sarici(&icerik);

        Self {
            kok,
            model_etiket,
            toplam_yuzde,
            durum_rozet,
            sicaklik_blok,
            guc_blok,
            yuk_blok,
            acik_kalma_blok,
            ana_grafik,
            cekirdek_baslik_sayi,
            cekirdek_izgara,
            cekirdek_kimlikleri: Vec::new(),
            cekirdek_kutulari: Vec::new(),
            fan_kart,
            fan_liste_kutu,
            fan_kimlikleri: Vec::new(),
            fan_satirlari: Vec::new(),
            baglam,
        }
    }

    pub fn guncelle(&mut self, cpu: &Cpu, ayar: &Ayar) {
        let dil = self.baglam.dil;
        let m = metin(dil);
        let model = cpu.model.trim();
        self.model_etiket
            .set_text(if model.is_empty() { m.sayfa_cpu } else { model });
        self.toplam_yuzde
            .set_text(&yuzde_tam(cpu.kullanim_yuzde, dil));

        // Sıcaklık ve genel durum
        let sicaklik_durum = match cpu.sicaklik_c.and_then(temiz_sonlu) {
            Some(s) => {
                let d = Durum::esikten(
                    s as f64,
                    ayar.cpu_sicaklik_uyari_c as f64,
                    ayar.cpu_sicaklik_kritik_c as f64,
                );
                let metin_s = match d {
                    Durum::Normal => sicaklik(s),
                    _ => format!("{} ({})", sicaklik(s), d.yazi(m)),
                };
                self.sicaklik_blok.deger.set_text(&metin_s);
                durum_sinifi_uygula(&self.sicaklik_blok.deger, d);
                flow_oge_gorunurlugu(&self.sicaklik_blok.kutu, true);
                d
            }
            None => {
                flow_oge_gorunurlugu(&self.sicaklik_blok.kutu, false);
                Durum::Normal
            }
        };
        self.durum_rozet.guncelle(sicaklik_durum);

        // Güç (watt)
        match cpu.guc_w.and_then(crate::bicim::temiz_negatif_olmayan) {
            Some(w) => {
                self.guc_blok.deger.set_text(&watt(w, dil));
                flow_oge_gorunurlugu(&self.guc_blok.kutu, true);
            }
            None => {
                flow_oge_gorunurlugu(&self.guc_blok.kutu, false);
            }
        }

        // Yük ortalaması
        let yuk = format!(
            "{} · {} · {}",
            ondalik(cpu.yuk_ortalamasi[0] as f64, 2, dil),
            ondalik(cpu.yuk_ortalamasi[1] as f64, 2, dil),
            ondalik(cpu.yuk_ortalamasi[2] as f64, 2, dil),
        );
        self.yuk_blok.deger.set_text(&yuk);
        self.acik_kalma_blok
            .deger
            .set_text(&sure(cpu.acik_kalma_sn, dil));

        // Çekirdek kutucukları (yalnız kimlikler değişince yeniden kurulur)
        let adet = cpu.cekirdekler.len().min(EN_COK_CEKIRDEK);
        let yeni_kimlikler: Vec<u32> = cpu.cekirdekler[..adet].iter().map(|c| c.no).collect();
        if self.cekirdek_kimlikleri != yeni_kimlikler {
            self.cekirdekleri_kur(&yeni_kimlikler);
        }

        if adet == 0 {
            self.cekirdek_baslik_sayi.set_text("");
        } else {
            let adet_s = adet.to_string();
            self.cekirdek_baslik_sayi
                .set_text(&doldur(m.cpu_is_parcacigi, &[("adet", &adet_s)]));
        }

        for (kutu, cekirdek) in self
            .cekirdek_kutulari
            .iter()
            .zip(&cpu.cekirdekler[..adet])
        {
            kutu.yuzde
                .set_text(&yuzde_tam(cekirdek.kullanim_yuzde, dil));

            match cekirdek.frekans_mhz {
                Some(mhz) => {
                    kutu.frekans.set_text(&frekans_ghz(mhz, dil));
                    kutu.frekans.set_visible(true);
                }
                None => kutu.frekans.set_visible(false),
            }

            match cekirdek.sicaklik_c.and_then(temiz_sonlu) {
                Some(s) => {
                    let d = Durum::esikten(
                        s as f64,
                        ayar.cpu_sicaklik_uyari_c as f64,
                        ayar.cpu_sicaklik_kritik_c as f64,
                    );
                    let metin_s = match d {
                        Durum::Normal => sicaklik(s),
                        _ => format!("{} ({})", sicaklik(s), d.yazi(m)),
                    };
                    kutu.sicaklik.set_text(&metin_s);
                    durum_sinifi_uygula(&kutu.sicaklik, d);
                    kutu.sicaklik.set_visible(true);
                }
                None => kutu.sicaklik.set_visible(false),
            }
        }

        self.grafikleri_ciz();
    }

    fn cekirdekleri_kur(&mut self, kimlikler: &[u32]) {
        while let Some(cocuk) = self.cekirdek_izgara.first_child() {
            self.cekirdek_izgara.remove(&cocuk);
        }
        self.cekirdek_kutulari.clear();
        self.cekirdek_kimlikleri = kimlikler.to_vec();

        // 4-64 iş parçacığı arasında okunaklı sütun sayısı
        let max_sutun = if kimlikler.len() <= 8 {
            4
        } else if kimlikler.len() <= 24 {
            6
        } else {
            8
        };
        self.cekirdek_izgara.set_max_children_per_line(max_sutun);

        let m = metin(self.baglam.dil);
        for (indeks, &no) in kimlikler.iter().enumerate() {
            let kart = gtk::Box::new(gtk::Orientation::Vertical, 6);
            kart.add_css_class("cekirdek-kart");

            let ust = gtk::Box::new(gtk::Orientation::Horizontal, 6);
            let ad = gtk::Label::new(None);
            let no_s = no.to_string();
            ad.set_text(&doldur(m.cpu_cekirdek_no, &[("no", &no_s)]));
            ad.set_xalign(0.0);
            ad.set_hexpand(true);
            ad.set_ellipsize(pango::EllipsizeMode::End);
            ad.add_css_class("kenar-baslik");

            let yuzde = gtk::Label::new(None);
            yuzde.set_text("—");
            yuzde.add_css_class("sayisal");
            yuzde.add_css_class("kenar-baslik");

            ust.append(&ad);
            ust.append(&yuzde);

            let alt_bilgi = gtk::Box::new(gtk::Orientation::Horizontal, 6);
            let frekans = gtk::Label::new(None);
            frekans.set_xalign(0.0);
            frekans.set_hexpand(true);
            frekans.set_ellipsize(pango::EllipsizeMode::End);
            frekans.add_css_class("soluk-yazi");
            frekans.add_css_class("sayisal");
            frekans.set_visible(false);

            let sicaklik_etiket = gtk::Label::new(None);
            sicaklik_etiket.set_ellipsize(pango::EllipsizeMode::End);
            sicaklik_etiket.add_css_class("soluk-yazi");
            sicaklik_etiket.add_css_class("sayisal");
            sicaklik_etiket.set_visible(false);

            alt_bilgi.append(&frekans);
            alt_bilgi.append(&sicaklik_etiket);

            let grafik = gtk::DrawingArea::new();
            grafik.set_content_height(38);
            grafik.set_hexpand(true);
            {
                let b = self.baglam.clone();
                grafik.set_draw_func(move |_area, cr, w, h| {
                    let palet = RenkPaleti::al(b.palet.get(), b.koyu.get());
                    let gecmis = b.gecmis.borrow();
                    if let Some(tampon) = gecmis.cekirdek_tamponu(indeks) {
                        let grafik_ayar = CizgiGrafikAyar::mini_yuzde();
                        cizgi_grafik_ciz(cr, w, h, &[(tampon, palet.cpu)], &grafik_ayar, &palet);
                    }
                });
            }

            kart.append(&ust);
            kart.append(&alt_bilgi);
            kart.append(&grafik);
            self.cekirdek_izgara.insert(&kart, -1);

            self.cekirdek_kutulari.push(CekirdekKutu {
                yuzde,
                frekans,
                sicaklik: sicaklik_etiket,
                grafik,
            });
        }
    }

    fn fanlari_guncelle(&mut self, fanlar: &[Fan]) {
        if fanlar.is_empty() {
            self.fan_kart.set_visible(false);
            return;
        }
        self.fan_kart.set_visible(true);
        let m = metin(self.baglam.dil);
        let degisti = fanlar.len() != self.fan_kimlikleri.len()
            || !fanlar
                .iter()
                .zip(&self.fan_kimlikleri)
                .all(|(f, (a, n, e))| f.aygit == *a && f.no == *n && f.etiket == *e);
        if degisti {
            while let Some(cocuk) = self.fan_liste_kutu.first_child() {
                self.fan_liste_kutu.remove(&cocuk);
            }
            self.fan_satirlari.clear();
            self.fan_kimlikleri = fanlar
                .iter()
                .map(|f| (f.aygit.clone(), f.no, f.etiket.clone()))
                .collect();
            for (i, fan) in fanlar.iter().enumerate() {
                let ad = fan_adi_bicimle(fan, i, m);
                let satir = AnahtarDegerSatir::yeni(&ad);
                self.fan_liste_kutu.append(&satir.kutu);
                self.fan_satirlari.push(satir);
            }
        }
        for (satir, fan) in self.fan_satirlari.iter().zip(fanlar) {
            satir.ayarla(&fan_devir_bicimle(fan.devir, m));
        }
    }

    pub fn temizle(&mut self) {
        self.toplam_yuzde.set_text("—");
        self.durum_rozet.guncelle(Durum::Normal);
        self.sicaklik_blok.deger.set_text("—");
        self.guc_blok.deger.set_text("—");
        self.yuk_blok.deger.set_text("—");
        self.acik_kalma_blok.deger.set_text("—");
        for kutu in &self.cekirdek_kutulari {
            kutu.yuzde.set_text("—");
            kutu.frekans.set_text("—");
            kutu.sicaklik.set_text("—");
        }
        for satir in &self.fan_satirlari {
            satir.deger.set_text("—");
        }
        self.grafikleri_ciz();
    }

    pub fn grafikleri_ciz(&self) {
        self.ana_grafik.queue_draw();
        for kutu in &self.cekirdek_kutulari {
            kutu.grafik.queue_draw();
        }
    }
}

impl Sayfa for CpuSayfasi {
    fn kimlik(&self) -> &'static str {
        "cpu"
    }

    fn baslik(&self) -> &'static str {
        metin(self.baglam.dil).sayfa_cpu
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
            cizgi_grafik_ciz(cr, w, h, &[(&gecmis.cpu_toplam, palet.cpu)], &ayar, &palet);
        });
        KenarGorsel::MiniGrafik(grafik)
    }

    fn kenar_ozeti(&self, olcum: &Olcum, ayar: &Ayar) -> Option<KenarOzet> {
        let dil = self.baglam.dil;
        let m = metin(dil);
        let cpu_yuzde = yuzde_tam(olcum.cpu.kullanim_yuzde, dil);
        match olcum.cpu.sicaklik_c.and_then(temiz_sonlu) {
            Some(s) => {
                let d = Durum::esikten(
                    s as f64,
                    ayar.cpu_sicaklik_uyari_c as f64,
                    ayar.cpu_sicaklik_kritik_c as f64,
                );
                let metin_s = match d {
                    Durum::Normal => format!("{cpu_yuzde} · {}", sicaklik(s)),
                    _ => format!("{cpu_yuzde} · {} · {}", sicaklik(s), d.yazi(m)),
                };
                Some(KenarOzet {
                    metin: metin_s,
                    durum: Some(d),
                })
            }
            None => Some(KenarOzet {
                metin: cpu_yuzde,
                durum: Some(Durum::Normal),
            }),
        }
    }

    fn guncelle(&mut self, olcum: &Olcum, ayar: &Ayar) {
        CpuSayfasi::guncelle(self, &olcum.cpu, ayar);
    }

    fn guncelle_satirdan(&mut self, satir: &AjanSatiri, ayar: &Ayar) {
        CpuSayfasi::guncelle(self, &satir.ajan.olcum.cpu, ayar);
        self.fanlari_guncelle(&satir.fanlar);
    }

    fn ciz(&self) {
        self.grafikleri_ciz();
    }

    fn temizle(&mut self) {
        CpuSayfasi::temizle(self);
    }
}

#[cfg(test)]
mod testler {
    use super::*;
    use ortak::metin::Dil;

    #[test]
    fn fan_devir_ve_ad_bicimi_iki_dilde() {
        let tr = metin(Dil::Tr);
        let en = metin(Dil::En);
        assert_eq!(fan_devir_bicimle(0, tr), "Duruyor");
        assert_eq!(fan_devir_bicimle(0, en), "Stopped");
        assert_eq!(fan_devir_bicimle(2400, tr), "2400 devir/dk");
        assert_eq!(fan_devir_bicimle(2400, en), "2400 RPM");

        let etiketsiz = Fan {
            aygit: "nct6775".to_owned(),
            no: 1,
            etiket: None,
            devir: 1200,
        };
        let etiketli = Fan {
            aygit: "nct6775".to_owned(),
            no: 2,
            etiket: Some("CPU Fan".to_owned()),
            devir: 2400,
        };
        assert_eq!(fan_adi_bicimle(&etiketsiz, 0, tr), "Fan 1");
        assert_eq!(fan_adi_bicimle(&etiketli, 1, tr), "CPU Fan");
    }
}
