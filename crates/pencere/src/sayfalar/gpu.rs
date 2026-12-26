//! Ekran kartı sayfası: üstte İşlemci sayfasıyla aynı tarzda büyük özet kartı
//! (kullanım yüzdesi, sıcaklık, güç, VRAM ve kullanım grafiği), altında ek
//! grafikler/ayrıntılar ve en altta Sürücü ve Durum kartı.
//!
//! `None` alanlar gizlenir; bütün alanları gizli kartlar da gizlenir; aynı bilgi
//! iki kez gösterilmez. Birden çok GPU desteklenir; hiç GPU yoksa sade bir bilgi
//! ekranı görünür.

use std::cell::Cell;
use std::rc::Rc;

use gtk::pango;
use gtk::prelude::*;

use ortak::ayar::Ayar;
use ortak::metin::{doldur, metin, Dil};
use ortak::olcum::{Gpu, GpuIslem, Olcum};

use crate::bicim::{
    bayt, hiz, oran, pencere_suresi, temiz_negatif_olmayan, watt, yuzde_tam, yuzde_tamsayi,
};
use crate::gecmis::{EN_COK_GPU, EN_COK_GPU_ISLEM};
use crate::grafik::{bolumlu_cubuk_ciz, cizgi_grafik_ciz, CizgiGrafikAyar};
use crate::renk::{durum_sinifi_uygula, Durum, RenkPaleti};
use crate::sayfalar::{
    flow_oge_gorunurlugu, kart_kutusu, sayfa_sarici, AnahtarDegerSatir, CizimBaglami, DurumRozet,
    KenarGorsel, KenarOzet, MetrikBlok, Sayfa, SayfaGrubu,
};

struct IslemSatiri {
    vram_etiket: gtk::Label,
}

struct GpuGorunumu {
    // 1. Üst büyük özet kartı (İşlemci sayfası tarzında)
    ad_etiket: gtk::Label,
    durum_rozet: DurumRozet,
    metrik_satir: gtk::Box,
    toplam_yuzde: gtk::Label,
    metrik_akisi: gtk::FlowBox,
    sicaklik_blok: MetrikBlok,
    guc_blok: MetrikBlok,
    vram_blok: MetrikBlok,
    kullanim_grafik_kutu: gtk::Box,
    kullanim_grafik: gtk::DrawingArea,
    // 2. Diğer kullanım birimleri kartı (çekirdek üstte olduğu için tekrarlanmaz)
    diger_birimler_kart: gtk::Box,
    bellek_denetleyici_satir: AnahtarDegerSatir,
    kodlayici_satir: AnahtarDegerSatir,
    cozucu_satir: AnahtarDegerSatir,
    // 3. VRAM doluluk çubuğu ve geçmişi kartı
    vram_kart: gtk::Box,
    vram_yuzde: gtk::Label,
    vram_cubuk: gtk::DrawingArea,
    vram_oran: Rc<Cell<f64>>,
    vram_grafik: gtk::DrawingArea,
    // 4. Sıcaklık ve Güç ayrıntıları + geçmiş grafikleri kartı
    isi_guc_kart: gtk::Box,
    yavaslama_satir: AnahtarDegerSatir,
    guc_siniri_satir: AnahtarDegerSatir,
    fan_satir: AnahtarDegerSatir,
    sicaklik_grafik_kutu: gtk::Box,
    sicaklik_grafik: gtk::DrawingArea,
    guc_grafik_kutu: gtk::Box,
    guc_grafik: gtk::DrawingArea,
    guc_siniri_hucre: Rc<Cell<f64>>,
    // 5. Saat hızları kartı
    saat_kart: gtk::Box,
    cekirdek_saat_satir: AnahtarDegerSatir,
    bellek_saat_satir: AnahtarDegerSatir,
    performans_satir: AnahtarDegerSatir,
    // 6. PCIe kartı
    pcie_kart: gtk::Box,
    pcie_baglanti_satir: AnahtarDegerSatir,
    pcie_gonderim_satir: AnahtarDegerSatir,
    pcie_alim_satir: AnahtarDegerSatir,
    // 7. GPU kullanan işlemler kartı
    islemler_kart: gtk::Box,
    islemler_liste: gtk::Box,
    islem_kimlikleri: Vec<(u32, String)>,
    islem_satirlari: Vec<IslemSatiri>,
    // 8. Sürücü ve Durum kartı (en altta)
    bilgi_kart: gtk::Box,
    mimari_satir: AnahtarDegerSatir,
    surucu_satir: AnahtarDegerSatir,
    kisitlama_kutu: gtk::Box,
    kisitlama_yazi: gtk::Label,
}

pub struct GpuSayfasi {
    pub kok: gtk::ScrolledWindow,
    bos_durum: adw::StatusPage,
    liste_kutu: gtk::Box,
    gpu_kimlikleri: Vec<String>,
    gpu_gorunumleri: Vec<GpuGorunumu>,
    baglam: CizimBaglami,
    gecmis_sn: u64,
}

impl GpuSayfasi {
    pub fn yeni(baglam: CizimBaglami, ayar: &Ayar) -> Self {
        let m = metin(baglam.dil);
        let icerik = gtk::Box::new(gtk::Orientation::Vertical, 20);

        let bos_durum = adw::StatusPage::builder()
            .icon_name("video-display-symbolic")
            .title(m.gpu_surucu_yok_baslik)
            .description(m.gpu_surucu_yok_aciklama)
            .vexpand(true)
            .build();

        let liste_kutu = gtk::Box::new(gtk::Orientation::Vertical, 24);
        liste_kutu.set_visible(false);

        icerik.append(&bos_durum);
        icerik.append(&liste_kutu);

        let kok = sayfa_sarici(&icerik);

        Self {
            kok,
            bos_durum,
            liste_kutu,
            gpu_kimlikleri: Vec::new(),
            gpu_gorunumleri: Vec::new(),
            baglam,
            gecmis_sn: ayar.gecmis_sn,
        }
    }

    pub fn guncelle(&mut self, gpular: &[Gpu], ayar: &Ayar) {
        let adet = gpular.len().min(EN_COK_GPU);
        if adet == 0 {
            self.bos_durum.set_visible(true);
            self.liste_kutu.set_visible(false);
            return;
        }

        self.bos_durum.set_visible(false);
        self.liste_kutu.set_visible(true);

        let yeni_kimlikler: Vec<String> = gpular[..adet]
            .iter()
            .enumerate()
            .map(|(i, g)| format!("{i}:{}", g.ad))
            .collect();
        if self.gpu_kimlikleri != yeni_kimlikler {
            self.gorunimleri_kur(&yeni_kimlikler);
        }

        let coklu = adet > 1;
        let dil = self.baglam.dil;
        for (indeks, (gorunum, gpu)) in self
            .gpu_gorunumleri
            .iter_mut()
            .zip(&gpular[..adet])
            .enumerate()
        {
            gorunum.guncelle(indeks, coklu, gpu, ayar, dil);
        }

        self.grafikleri_ciz();
    }

    fn gorunimleri_kur(&mut self, kimlikler: &[String]) {
        while let Some(cocuk) = self.liste_kutu.first_child() {
            self.liste_kutu.remove(&cocuk);
        }
        self.gpu_gorunumleri.clear();
        self.gpu_kimlikleri = kimlikler.to_vec();

        for indeks in 0..kimlikler.len() {
            let (bolum, gorunum) = GpuGorunumu::yeni(indeks, &self.baglam, self.gecmis_sn);
            self.liste_kutu.append(&bolum);
            self.gpu_gorunumleri.push(gorunum);
        }
    }

    pub fn temizle(&mut self) {
        for g in &mut self.gpu_gorunumleri {
            g.temizle();
        }
        self.grafikleri_ciz();
    }

    pub fn grafikleri_ciz(&self) {
        for g in &self.gpu_gorunumleri {
            g.grafikleri_ciz();
        }
    }
}

impl Sayfa for GpuSayfasi {
    fn kimlik(&self) -> &'static str {
        "gpu"
    }

    fn baslik(&self) -> &'static str {
        metin(self.baglam.dil).sayfa_gpu
    }

    fn grup(&self) -> SayfaGrubu {
        SayfaGrubu::Donanim
    }

    fn kullanilabilir(&self, son_olcum: Option<&Olcum>) -> bool {
        // Ölçüm henüz gelmediyse veya bağlantı koptuğunda satır titremesin;
        // ölçüm geldiğinde GPU yoksa gizlenir.
        son_olcum.is_none_or(|o| !o.gpular.is_empty())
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
            if let Some(gg) = gecmis.gpu_gecmisi(0) {
                let ayar = CizgiGrafikAyar::mini_yuzde();
                cizgi_grafik_ciz(cr, w, h, &[(&gg.kullanim, palet.gpu)], &ayar, &palet);
            }
        });
        KenarGorsel::MiniGrafik(grafik)
    }

    fn kenar_ozeti(&self, olcum: &Olcum, ayar: &Ayar) -> Option<KenarOzet> {
        let dil = self.baglam.dil;
        let m = metin(dil);
        if let Some(gpu) = olcum.gpular.first() {
            let mut parcalar: Vec<String> = Vec::new();
            if let Some(k) = gpu.kullanim_yuzde {
                parcalar.push(yuzde_tamsayi(k, dil));
            }
            let mut durum = Durum::Normal;
            if let Some(s) = gpu.sicaklik_c {
                durum = Durum::esikten(
                    s as f64,
                    ayar.gpu_sicaklik_uyari_c as f64,
                    ayar.gpu_sicaklik_kritik_c as f64,
                );
                parcalar.push(format!("{s}°C"));
                if durum != Durum::Normal {
                    parcalar.push(durum.yazi(m).to_owned());
                }
            }
            let metin_s = if parcalar.is_empty() {
                m.durum_etkin.to_owned()
            } else {
                parcalar.join(" · ")
            };
            Some(KenarOzet {
                metin: metin_s,
                durum: Some(durum),
            })
        } else {
            Some(KenarOzet {
                metin: m.durum_yok.to_owned(),
                durum: None,
            })
        }
    }

    fn guncelle(&mut self, olcum: &Olcum, ayar: &Ayar) {
        GpuSayfasi::guncelle(self, &olcum.gpular, ayar);
    }

    fn ciz(&self) {
        self.grafikleri_ciz();
    }

    fn temizle(&mut self) {
        GpuSayfasi::temizle(self);
    }
}

impl GpuGorunumu {
    fn yeni(indeks: usize, baglam: &CizimBaglami, gecmis_sn: u64) -> (gtk::Box, Self) {
        let dil = baglam.dil;
        let m = metin(dil);
        let kok = gtk::Box::new(gtk::Orientation::Vertical, 14);

        // 1. Üst büyük özet kartı (İşlemci sayfasındaki özet kartıyla aynı düzen)
        let ust_kart = kart_kutusu(None);

        let baslik_satir = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        let ad_etiket = gtk::Label::new(None);
        ad_etiket.set_text(m.sayfa_gpu);
        ad_etiket.set_xalign(0.0);
        ad_etiket.set_hexpand(true);
        ad_etiket.set_ellipsize(pango::EllipsizeMode::End);
        ad_etiket.add_css_class("bolum-baslik");

        let durum_rozet = DurumRozet::yeni(dil);
        baslik_satir.append(&ad_etiket);
        baslik_satir.append(&durum_rozet.etiket);
        ust_kart.append(&baslik_satir);

        let metrik_satir = gtk::Box::new(gtk::Orientation::Horizontal, 24);
        metrik_satir.set_margin_top(4);
        metrik_satir.set_margin_bottom(4);

        let toplam_yuzde = gtk::Label::new(None);
        toplam_yuzde.set_text("—");
        toplam_yuzde.set_xalign(0.0);
        toplam_yuzde.add_css_class("buyuk-yuzde");
        metrik_satir.append(&toplam_yuzde);

        let metrik_akisi = gtk::FlowBox::new();
        metrik_akisi.set_selection_mode(gtk::SelectionMode::None);
        metrik_akisi.set_hexpand(true);
        metrik_akisi.set_column_spacing(20);
        metrik_akisi.set_row_spacing(8);
        metrik_akisi.set_min_children_per_line(1);
        metrik_akisi.set_max_children_per_line(3);

        let sicaklik_blok = MetrikBlok::yeni(m.cpu_sicaklik);
        let guc_blok = MetrikBlok::yeni(m.cpu_guc);
        let vram_blok = MetrikBlok::yeni(m.gpu_vram_kisa);

        metrik_akisi.insert(&sicaklik_blok.kutu, -1);
        metrik_akisi.insert(&guc_blok.kutu, -1);
        metrik_akisi.insert(&vram_blok.kutu, -1);

        metrik_satir.append(&metrik_akisi);
        ust_kart.append(&metrik_satir);

        let kullanim_grafik = gtk::DrawingArea::new();
        kullanim_grafik.set_content_height(150);
        kullanim_grafik.set_hexpand(true);
        {
            let b = baglam.clone();
            kullanim_grafik.set_draw_func(move |_area, cr, w, h| {
                let palet = RenkPaleti::al(b.palet.get(), b.koyu.get());
                let gecmis = b.gecmis.borrow();
                if let Some(gg) = gecmis.gpu_gecmisi(indeks) {
                    let ayar = CizgiGrafikAyar::yuzde_buyuk(b.dil);
                    cizgi_grafik_ciz(cr, w, h, &[(&gg.kullanim, palet.gpu)], &ayar, &palet);
                }
            });
        }
        let kullanim_grafik_kutu =
            grafik_bolumu(m.gpu_kullanim_gecmisi, gecmis_sn, dil, &kullanim_grafik);
        ust_kart.append(&kullanim_grafik_kutu);
        kok.append(&ust_kart);

        // 2. Diğer kullanım birimleri kartı (çekirdek kullanımı üstte olduğu için tekrarlanmaz)
        let diger_birimler_kart = kart_kutusu(Some(m.gpu_kart_diger_birimler));
        let bellek_denetleyici_satir = AnahtarDegerSatir::yeni(m.gpu_bellek_denetleyici);
        let kodlayici_satir = AnahtarDegerSatir::yeni(m.gpu_kodlayici);
        let cozucu_satir = AnahtarDegerSatir::yeni(m.gpu_cozucu);
        diger_birimler_kart.append(&bellek_denetleyici_satir.kutu);
        diger_birimler_kart.append(&kodlayici_satir.kutu);
        diger_birimler_kart.append(&cozucu_satir.kutu);
        kok.append(&diger_birimler_kart);

        // 3. VRAM doluluk çubuğu ve geçmişi kartı (kapasite özeti üstte, burada çubuk + yüzde + geçmiş)
        let vram_kart = kart_kutusu(None);
        let vram_ust = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        let vram_baslik = gtk::Label::new(None);
        vram_baslik.set_text(m.gpu_kart_vram);
        vram_baslik.set_xalign(0.0);
        vram_baslik.set_hexpand(true);
        vram_baslik.add_css_class("kart-baslik");

        let vram_yuzde = gtk::Label::new(None);
        vram_yuzde.set_text("—");
        vram_yuzde.add_css_class("orta-deger");
        vram_ust.append(&vram_baslik);
        vram_ust.append(&vram_yuzde);
        vram_kart.append(&vram_ust);

        let vram_oran = Rc::new(Cell::new(0.0_f64));
        let vram_cubuk = gtk::DrawingArea::new();
        vram_cubuk.set_content_height(14);
        vram_cubuk.set_hexpand(true);
        {
            let b = baglam.clone();
            let o = vram_oran.clone();
            vram_cubuk.set_draw_func(move |_area, cr, w, h| {
                let palet = RenkPaleti::al(b.palet.get(), b.koyu.get());
                bolumlu_cubuk_ciz(cr, w, h, &[(o.get(), palet.gpu)], palet.cubuk_arka);
            });
        }
        vram_kart.append(&vram_cubuk);

        let vram_grafik = gtk::DrawingArea::new();
        vram_grafik.set_content_height(100);
        vram_grafik.set_hexpand(true);
        {
            let b = baglam.clone();
            vram_grafik.set_draw_func(move |_area, cr, w, h| {
                let palet = RenkPaleti::al(b.palet.get(), b.koyu.get());
                let gecmis = b.gecmis.borrow();
                if let Some(gg) = gecmis.gpu_gecmisi(indeks) {
                    let ayar = CizgiGrafikAyar::yuzde_buyuk(b.dil);
                    cizgi_grafik_ciz(cr, w, h, &[(&gg.vram_yuzde, palet.gpu)], &ayar, &palet);
                }
            });
        }
        let vram_grafik_kutu = grafik_bolumu(m.gpu_vram_gecmisi, gecmis_sn, dil, &vram_grafik);
        vram_kart.append(&vram_grafik_kutu);
        kok.append(&vram_kart);

        // 4. Sıcaklık ve Güç ayrıntıları (anlık değerler üst kartta, burada sınır/fan ve grafikler)
        let isi_guc_kart = kart_kutusu(Some(m.gpu_kart_isi_guc));
        let yavaslama_satir = AnahtarDegerSatir::yeni(m.gpu_yavaslama_sicakligi);
        let guc_siniri_satir = AnahtarDegerSatir::yeni(m.gpu_guc_siniri);
        let fan_satir = AnahtarDegerSatir::yeni(m.gpu_fan_hizi);
        isi_guc_kart.append(&yavaslama_satir.kutu);
        isi_guc_kart.append(&guc_siniri_satir.kutu);
        isi_guc_kart.append(&fan_satir.kutu);

        let sicaklik_grafik = gtk::DrawingArea::new();
        sicaklik_grafik.set_content_height(95);
        sicaklik_grafik.set_hexpand(true);
        {
            let b = baglam.clone();
            sicaklik_grafik.set_draw_func(move |_area, cr, w, h| {
                let palet = RenkPaleti::al(b.palet.get(), b.koyu.get());
                let gecmis = b.gecmis.borrow();
                if let Some(gg) = gecmis.gpu_gecmisi(indeks) {
                    let ayar = CizgiGrafikAyar {
                        tavan: Some(110.0),
                        min_tavan: 110.0,
                        izgara_goster: true,
                        dolgu_goster: true,
                        cizgi_kalinligi: 2.0,
                        tavan_etiketi: Some("110°C".to_owned()),
                    };
                    cizgi_grafik_ciz(cr, w, h, &[(&gg.sicaklik, palet.sicaklik)], &ayar, &palet);
                }
            });
        }
        let sicaklik_grafik_kutu =
            grafik_bolumu(m.gpu_sicaklik_gecmisi, gecmis_sn, dil, &sicaklik_grafik);
        isi_guc_kart.append(&sicaklik_grafik_kutu);

        let guc_siniri_hucre = Rc::new(Cell::new(0.0_f64));
        let guc_grafik = gtk::DrawingArea::new();
        guc_grafik.set_content_height(95);
        guc_grafik.set_hexpand(true);
        {
            let b = baglam.clone();
            let sinir = guc_siniri_hucre.clone();
            guc_grafik.set_draw_func(move |_area, cr, w, h| {
                let palet = RenkPaleti::al(b.palet.get(), b.koyu.get());
                let gecmis = b.gecmis.borrow();
                if let Some(gg) = gecmis.gpu_gecmisi(indeks) {
                    let s = sinir.get();
                    let ayar = if s > 0.0 {
                        CizgiGrafikAyar {
                            tavan: Some(s),
                            min_tavan: s,
                            izgara_goster: true,
                            dolgu_goster: true,
                            cizgi_kalinligi: 2.0,
                            tavan_etiketi: Some(watt(s as f32, b.dil)),
                        }
                    } else {
                        let en_buyuk = (gg.guc.en_buyuk() as f64).max(50.0) * 1.1;
                        CizgiGrafikAyar::otomatik_buyuk(50.0, Some(watt(en_buyuk as f32, b.dil)))
                    };
                    cizgi_grafik_ciz(cr, w, h, &[(&gg.guc, palet.guc)], &ayar, &palet);
                }
            });
        }
        let guc_grafik_kutu = grafik_bolumu(m.gpu_guc_gecmisi, gecmis_sn, dil, &guc_grafik);
        isi_guc_kart.append(&guc_grafik_kutu);
        kok.append(&isi_guc_kart);

        // 5. Saat hızları kartı
        let saat_kart = kart_kutusu(Some(m.gpu_kart_saat));
        let cekirdek_saat_satir = AnahtarDegerSatir::yeni(m.gpu_cekirdek_saati);
        let bellek_saat_satir = AnahtarDegerSatir::yeni(m.gpu_bellek_saati);
        let performans_satir = AnahtarDegerSatir::yeni(m.gpu_performans_durumu);
        saat_kart.append(&cekirdek_saat_satir.kutu);
        saat_kart.append(&bellek_saat_satir.kutu);
        saat_kart.append(&performans_satir.kutu);
        kok.append(&saat_kart);

        // 6. PCIe kartı
        let pcie_kart = kart_kutusu(Some(m.gpu_kart_pcie));
        let pcie_baglanti_satir = AnahtarDegerSatir::yeni(m.gpu_baglanti);
        let pcie_gonderim_satir = AnahtarDegerSatir::yeni(m.gpu_gonderim_hizi);
        let pcie_alim_satir = AnahtarDegerSatir::yeni(m.gpu_alim_hizi);
        pcie_kart.append(&pcie_baglanti_satir.kutu);
        pcie_kart.append(&pcie_gonderim_satir.kutu);
        pcie_kart.append(&pcie_alim_satir.kutu);
        kok.append(&pcie_kart);

        // 7. GPU kullanan işlemler kartı
        let islemler_kart = kart_kutusu(Some(m.gpu_kart_islemler));
        let islemler_liste = gtk::Box::new(gtk::Orientation::Vertical, 6);
        islemler_kart.append(&islemler_liste);
        kok.append(&islemler_kart);

        // 8. Sürücü ve Durum kartı (en altta)
        let bilgi_kart = kart_kutusu(Some(m.gpu_kart_surucu));
        let mimari_satir = AnahtarDegerSatir::yeni(m.gpu_mimari);
        let surucu_satir = AnahtarDegerSatir::yeni(m.gpu_surucu_surumu);
        bilgi_kart.append(&mimari_satir.kutu);
        bilgi_kart.append(&surucu_satir.kutu);

        let kisitlama_kutu = gtk::Box::new(gtk::Orientation::Vertical, 4);
        kisitlama_kutu.add_css_class("kisitlama-kutu");
        kisitlama_kutu.set_visible(false);
        let kisitlama_baslik = gtk::Label::new(None);
        kisitlama_baslik.set_text(m.gpu_kisitlama_baslik);
        kisitlama_baslik.set_xalign(0.0);
        kisitlama_baslik.add_css_class("kenar-baslik");
        kisitlama_baslik.add_css_class("durum-uyari");
        let kisitlama_yazi = gtk::Label::new(None);
        kisitlama_yazi.set_xalign(0.0);
        kisitlama_yazi.set_wrap(true);
        kisitlama_kutu.append(&kisitlama_baslik);
        kisitlama_kutu.append(&kisitlama_yazi);
        bilgi_kart.append(&kisitlama_kutu);
        kok.append(&bilgi_kart);

        let gorunum = Self {
            ad_etiket,
            durum_rozet,
            metrik_satir,
            toplam_yuzde,
            metrik_akisi,
            sicaklik_blok,
            guc_blok,
            vram_blok,
            kullanim_grafik_kutu,
            kullanim_grafik,
            diger_birimler_kart,
            bellek_denetleyici_satir,
            kodlayici_satir,
            cozucu_satir,
            vram_kart,
            vram_yuzde,
            vram_cubuk,
            vram_oran,
            vram_grafik,
            isi_guc_kart,
            yavaslama_satir,
            guc_siniri_satir,
            fan_satir,
            sicaklik_grafik_kutu,
            sicaklik_grafik,
            guc_grafik_kutu,
            guc_grafik,
            guc_siniri_hucre,
            saat_kart,
            cekirdek_saat_satir,
            bellek_saat_satir,
            performans_satir,
            pcie_kart,
            pcie_baglanti_satir,
            pcie_gonderim_satir,
            pcie_alim_satir,
            islemler_kart,
            islemler_liste,
            islem_kimlikleri: Vec::new(),
            islem_satirlari: Vec::new(),
            bilgi_kart,
            mimari_satir,
            surucu_satir,
            kisitlama_kutu,
            kisitlama_yazi,
        };

        (kok, gorunum)
    }

    fn guncelle(&mut self, indeks: usize, coklu: bool, gpu: &Gpu, ayar: &Ayar, dil: Dil) {
        let m = metin(dil);
        let ad = gpu.ad.trim();
        let baslik = if coklu {
            if ad.is_empty() {
                format!("GPU {indeks}")
            } else {
                format!("GPU {indeks} — {ad}")
            }
        } else if ad.is_empty() {
            m.sayfa_gpu.to_owned()
        } else {
            ad.to_owned()
        };
        self.ad_etiket.set_text(&baslik);

        // Sıcaklık durumu
        let sicaklik_durum = match gpu.sicaklik_c {
            Some(s) => Durum::esikten(
                s as f64,
                ayar.gpu_sicaklik_uyari_c as f64,
                ayar.gpu_sicaklik_kritik_c as f64,
            ),
            None => Durum::Normal,
        };
        self.durum_rozet.guncelle(sicaklik_durum);

        // 1. Üst büyük özet kartı
        let yuzde_var = match gpu.kullanim_yuzde {
            Some(v) => {
                self.toplam_yuzde.set_text(&yuzde_tamsayi(v, dil));
                self.toplam_yuzde.set_visible(true);
                self.kullanim_grafik_kutu.set_visible(true);
                true
            }
            None => {
                self.toplam_yuzde.set_visible(false);
                self.kullanim_grafik_kutu.set_visible(false);
                false
            }
        };

        let mut akis_dolu = false;
        match gpu.sicaklik_c {
            Some(s) => {
                let metin_s = match sicaklik_durum {
                    Durum::Normal => format!("{s}°C"),
                    _ => format!("{s}°C ({})", sicaklik_durum.yazi(m)),
                };
                self.sicaklik_blok.deger.set_text(&metin_s);
                durum_sinifi_uygula(&self.sicaklik_blok.deger, sicaklik_durum);
                flow_oge_gorunurlugu(&self.sicaklik_blok.kutu, true);
                akis_dolu = true;
            }
            None => flow_oge_gorunurlugu(&self.sicaklik_blok.kutu, false),
        }

        match gpu.guc_w.and_then(temiz_negatif_olmayan) {
            Some(w) => {
                self.guc_blok.deger.set_text(&watt(w, dil));
                flow_oge_gorunurlugu(&self.guc_blok.kutu, true);
                akis_dolu = true;
            }
            None => flow_oge_gorunurlugu(&self.guc_blok.kutu, false),
        }

        match (gpu.vram_kullanilan, gpu.vram_toplam) {
            (Some(k), Some(t)) if t > 0 => {
                self.vram_blok
                    .deger
                    .set_text(&format!("{} / {}", bayt(k, dil), bayt(t, dil)));
                flow_oge_gorunurlugu(&self.vram_blok.kutu, true);
                akis_dolu = true;
            }
            (Some(k), None) => {
                self.vram_blok.deger.set_text(&bayt(k, dil));
                flow_oge_gorunurlugu(&self.vram_blok.kutu, true);
                akis_dolu = true;
            }
            (None, Some(t)) if t > 0 => {
                let boyut_s = bayt(t, dil);
                self.vram_blok
                    .deger
                    .set_text(&doldur(m.gpu_toplam_vram, &[("boyut", &boyut_s)]));
                flow_oge_gorunurlugu(&self.vram_blok.kutu, true);
                akis_dolu = true;
            }
            _ => flow_oge_gorunurlugu(&self.vram_blok.kutu, false),
        }

        self.metrik_akisi.set_visible(akis_dolu);
        self.metrik_satir.set_visible(yuzde_var || akis_dolu);

        // 2. Diğer kullanım birimleri kartı
        let mut diger_dolu = false;
        match gpu.bellek_denetleyici_yuzde {
            Some(v) => {
                self.bellek_denetleyici_satir.ayarla(&yuzde_tamsayi(v, dil));
                diger_dolu = true;
            }
            None => self.bellek_denetleyici_satir.gizle(),
        }
        match gpu.kodlayici_yuzde {
            Some(v) => {
                self.kodlayici_satir.ayarla(&yuzde_tamsayi(v, dil));
                diger_dolu = true;
            }
            None => self.kodlayici_satir.gizle(),
        }
        match gpu.cozucu_yuzde {
            Some(v) => {
                self.cozucu_satir.ayarla(&yuzde_tamsayi(v, dil));
                diger_dolu = true;
            }
            None => self.cozucu_satir.gizle(),
        }
        self.diger_birimler_kart.set_visible(diger_dolu);

        // 3. VRAM doluluk çubuğu ve geçmişi kartı (kapasite üstte, burada tekrar yok)
        match (gpu.vram_kullanilan, gpu.vram_toplam) {
            (Some(k), Some(t)) if t > 0 => {
                let o = oran(k, t);
                self.vram_oran.set(o);
                self.vram_yuzde
                    .set_text(&yuzde_tam((o * 100.0) as f32, dil));
                self.vram_kart.set_visible(true);
            }
            _ => {
                self.vram_oran.set(0.0);
                self.vram_kart.set_visible(false);
            }
        }

        // 4. Sıcaklık ve Güç ayrıntıları + geçmiş grafikleri kartı
        let mut isi_guc_dolu = false;
        match gpu.yavaslama_sicakligi_c {
            Some(s) => {
                self.yavaslama_satir.ayarla(&format!("{s}°C"));
                isi_guc_dolu = true;
            }
            None => self.yavaslama_satir.gizle(),
        }
        match gpu.guc_siniri_w.and_then(temiz_negatif_olmayan) {
            Some(s) if s > 0.0 => {
                self.guc_siniri_hucre.set(s as f64);
                self.guc_siniri_satir.ayarla(&watt(s, dil));
                isi_guc_dolu = true;
            }
            _ => {
                self.guc_siniri_hucre.set(0.0);
                self.guc_siniri_satir.gizle();
            }
        }
        match gpu.fan_yuzde {
            Some(f) => {
                self.fan_satir.ayarla(&yuzde_tamsayi(f, dil));
                isi_guc_dolu = true;
            }
            None => self.fan_satir.gizle(),
        }
        if gpu.sicaklik_c.is_some() {
            self.sicaklik_grafik_kutu.set_visible(true);
            isi_guc_dolu = true;
        } else {
            self.sicaklik_grafik_kutu.set_visible(false);
        }
        if gpu.guc_w.and_then(temiz_negatif_olmayan).is_some() {
            self.guc_grafik_kutu.set_visible(true);
            isi_guc_dolu = true;
        } else {
            self.guc_grafik_kutu.set_visible(false);
        }
        self.isi_guc_kart.set_visible(isi_guc_dolu);

        // 5. Saat hızları kartı
        let mut saat_dolu = false;
        match (gpu.cekirdek_mhz, gpu.cekirdek_en_cok_mhz) {
            (Some(s), Some(mx)) => {
                self.cekirdek_saat_satir
                    .ayarla(&format!("{s} / {mx} MHz"));
                saat_dolu = true;
            }
            (Some(s), None) => {
                self.cekirdek_saat_satir.ayarla(&format!("{s} MHz"));
                saat_dolu = true;
            }
            (None, Some(mx)) => {
                let mhz_s = mx.to_string();
                self.cekirdek_saat_satir
                    .ayarla(&doldur(m.gpu_en_cok_mhz, &[("mhz", &mhz_s)]));
                saat_dolu = true;
            }
            (None, None) => self.cekirdek_saat_satir.gizle(),
        }
        match (gpu.bellek_mhz, gpu.bellek_en_cok_mhz) {
            (Some(s), Some(mx)) => {
                self.bellek_saat_satir.ayarla(&format!("{s} / {mx} MHz"));
                saat_dolu = true;
            }
            (Some(s), None) => {
                self.bellek_saat_satir.ayarla(&format!("{s} MHz"));
                saat_dolu = true;
            }
            (None, Some(mx)) => {
                let mhz_s = mx.to_string();
                self.bellek_saat_satir
                    .ayarla(&doldur(m.gpu_en_cok_mhz, &[("mhz", &mhz_s)]));
                saat_dolu = true;
            }
            (None, None) => self.bellek_saat_satir.gizle(),
        }
        match gpu.performans_durumu {
            Some(p) => {
                self.performans_satir.ayarla(&format!("P{p}"));
                saat_dolu = true;
            }
            None => self.performans_satir.gizle(),
        }
        self.saat_kart.set_visible(saat_dolu);

        // 6. PCIe kartı
        let mut pcie_dolu = false;
        match (gpu.pcie_nesil, gpu.pcie_hat) {
            (Some(n), Some(h)) => {
                self.pcie_baglanti_satir.ayarla(&format!("Gen {n} ×{h}"));
                pcie_dolu = true;
            }
            (Some(n), None) => {
                self.pcie_baglanti_satir.ayarla(&format!("Gen {n}"));
                pcie_dolu = true;
            }
            (None, Some(h)) => {
                self.pcie_baglanti_satir.ayarla(&format!("×{h}"));
                pcie_dolu = true;
            }
            (None, None) => self.pcie_baglanti_satir.gizle(),
        }
        match gpu.pcie_gonderim_bayt_sn {
            Some(g) => {
                self.pcie_gonderim_satir.ayarla(&hiz(g, dil));
                pcie_dolu = true;
            }
            None => self.pcie_gonderim_satir.gizle(),
        }
        match gpu.pcie_alim_bayt_sn {
            Some(a) => {
                self.pcie_alim_satir.ayarla(&hiz(a, dil));
                pcie_dolu = true;
            }
            None => self.pcie_alim_satir.gizle(),
        }
        self.pcie_kart.set_visible(pcie_dolu);

        // 7. GPU kullanan işlemler kartı
        let islem_adet = gpu.islemler.len().min(EN_COK_GPU_ISLEM);
        if islem_adet == 0 {
            self.islemler_kart.set_visible(false);
        } else {
            self.islemler_kart.set_visible(true);
            self.islemleri_guncelle(&gpu.islemler[..islem_adet], dil);
        }

        // 8. Sürücü ve Durum kartı (en altta)
        let mut bilgi_dolu = false;
        match gpu.mimari.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(mi) => {
                self.mimari_satir.ayarla(mi);
                bilgi_dolu = true;
            }
            None => self.mimari_satir.gizle(),
        }
        match gpu.surucu.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(s) => {
                self.surucu_satir.ayarla(s);
                bilgi_dolu = true;
            }
            None => self.surucu_satir.gizle(),
        }
        let temiz_kisitlamalar: Vec<&str> = gpu
            .kisitlama_nedenleri
            .iter()
            .map(String::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        if temiz_kisitlamalar.is_empty() {
            self.kisitlama_kutu.set_visible(false);
        } else {
            self.kisitlama_yazi.set_text(&temiz_kisitlamalar.join(" · "));
            self.kisitlama_kutu.set_visible(true);
            bilgi_dolu = true;
        }
        self.bilgi_kart.set_visible(bilgi_dolu);
    }

    fn islemleri_guncelle(&mut self, islemler: &[GpuIslem], dil: Dil) {
        let m = metin(dil);
        let yeni_kimlikler: Vec<(u32, String)> = islemler
            .iter()
            .map(|i| (i.pid, i.ad.clone()))
            .collect();

        if self.islem_kimlikleri != yeni_kimlikler {
            while let Some(cocuk) = self.islemler_liste.first_child() {
                self.islemler_liste.remove(&cocuk);
            }
            self.islem_satirlari.clear();
            self.islem_kimlikleri = yeni_kimlikler;

            for (pid, ad) in &self.islem_kimlikleri {
                let satir = gtk::Box::new(gtk::Orientation::Horizontal, 10);

                let ad_etiket = gtk::Label::new(None);
                ad_etiket.set_text(if ad.trim().is_empty() {
                    m.gpu_bilinmeyen_islem
                } else {
                    ad
                });
                ad_etiket.set_xalign(0.0);
                ad_etiket.set_hexpand(true);
                ad_etiket.set_ellipsize(pango::EllipsizeMode::End);

                let pid_etiket = gtk::Label::new(None);
                pid_etiket.set_text(&format!("PID {pid}"));
                pid_etiket.add_css_class("soluk-yazi");
                pid_etiket.add_css_class("sayisal");

                let vram_etiket = gtk::Label::new(None);
                vram_etiket.set_xalign(1.0);
                vram_etiket.add_css_class("sayisal");
                vram_etiket.set_visible(false);

                satir.append(&ad_etiket);
                satir.append(&pid_etiket);
                satir.append(&vram_etiket);
                self.islemler_liste.append(&satir);

                self.islem_satirlari.push(IslemSatiri { vram_etiket });
            }
        }

        for (satir, islem) in self.islem_satirlari.iter().zip(islemler) {
            match islem.vram {
                Some(v) => {
                    satir.vram_etiket.set_text(&bayt(v, dil));
                    satir.vram_etiket.set_visible(true);
                }
                None => satir.vram_etiket.set_visible(false),
            }
        }
    }

    fn temizle(&mut self) {
        self.durum_rozet.guncelle(Durum::Normal);
        self.toplam_yuzde.set_text("—");
        self.sicaklik_blok.deger.set_text("—");
        self.guc_blok.deger.set_text("—");
        self.vram_blok.deger.set_text("—");
        self.bellek_denetleyici_satir.deger.set_text("—");
        self.kodlayici_satir.deger.set_text("—");
        self.cozucu_satir.deger.set_text("—");
        self.vram_oran.set(0.0);
        self.vram_yuzde.set_text("—");
        self.fan_satir.deger.set_text("—");
        self.cekirdek_saat_satir.deger.set_text("—");
        self.bellek_saat_satir.deger.set_text("—");
        self.pcie_gonderim_satir.deger.set_text("—");
        self.pcie_alim_satir.deger.set_text("—");
    }

    fn grafikleri_ciz(&self) {
        if self.kullanim_grafik_kutu.is_visible() {
            self.kullanim_grafik.queue_draw();
        }
        if self.vram_kart.is_visible() {
            self.vram_cubuk.queue_draw();
            self.vram_grafik.queue_draw();
        }
        if self.sicaklik_grafik_kutu.is_visible() {
            self.sicaklik_grafik.queue_draw();
        }
        if self.guc_grafik_kutu.is_visible() {
            self.guc_grafik.queue_draw();
        }
    }
}

fn grafik_bolumu(
    baslik: &str,
    gecmis_sn: u64,
    dil: Dil,
    grafik: &gtk::DrawingArea,
) -> gtk::Box {
    let kutu = gtk::Box::new(gtk::Orientation::Vertical, 6);
    kutu.set_margin_top(4);

    let ust = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let ad = gtk::Label::new(None);
    ad.set_text(baslik);
    ad.set_xalign(0.0);
    ad.set_hexpand(true);
    ad.add_css_class("soluk-yazi");

    let pencere = gtk::Label::new(None);
    pencere.set_text(&pencere_suresi(gecmis_sn, dil));
    pencere.add_css_class("soluk-yazi");

    ust.append(&ad);
    ust.append(&pencere);
    kutu.append(&ust);
    kutu.append(grafik);
    kutu
}
