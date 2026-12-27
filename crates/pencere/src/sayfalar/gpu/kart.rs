//! Tek bir ekran kartının GTK widget ağacı ve canlı güncellemesi.
//!
//! NVIDIA kartlarının mevcut görünümü aynen korunur; Intel ve AMD'ye özgü alanlar
//! (paylaşımlı RAM, BIOS ayrılmış RAM, uykuda kartı, kapsam uyarısı, hotspot/bellek
//! sıcaklığı, fan devri, ortak video birimi, işlemci dahil güç, çekirdek sürücüsü,
//! işlem yüzde/RAM sütunları) yalnızca mevcut olduğunda görünür.

use std::cell::Cell;
use std::rc::Rc;

use gtk::pango;
use gtk::prelude::*;

use ortak::ayar::Ayar;
use ortak::metin::{doldur, metin, Dil};
use ortak::olcum::{Gpu, GpuEki};

use crate::bicim::{
    bayt, hiz, pencere_suresi, temiz_negatif_olmayan, watt, yuzde_tamsayi,
};
use crate::grafik::{bolumlu_cubuk_ciz, cizgi_grafik_ciz, CizgiGrafikAyar};
use crate::renk::{durum_sinifi_uygula, Durum, RenkPaleti};
use crate::sayfalar::{
    flow_oge_gorunurlugu, kart_kutusu, AnahtarDegerSatir, CizimBaglami, DurumRozet, MetrikBlok,
};

use super::mantik::{
    bellek_planla, fan_devir_metni, guc_metni, islem_sutunlari, islemleri_esle, kart_basligi,
    kart_gorunurlugu, kendi_surecleri_notu_goster, surucu_satiri, EslesmisGpuIslem, IslemSutunlari,
};

struct IslemSatiri {
    yuzde_etiket: gtk::Label,
    ram_etiket: gtk::Label,
    vram_etiket: gtk::Label,
}

pub(super) struct GpuGorunumu {
    // Uykuda kartı (kart güç tasarrufundayken aktif kutu gizlenir, yalnız bu kart görünür)
    uykuda_kart: gtk::Box,
    uykuda_ad_etiket: gtk::Label,
    aktif_kutu: gtk::Box,

    // 1. Üst büyük özet kartı (İşlemci sayfası tarzında)
    ad_etiket: gtk::Label,
    durum_rozet: DurumRozet,
    paylasimli_not: gtk::Label,
    metrik_satir: gtk::Box,
    yuzde_kutu: gtk::Box,
    toplam_yuzde: gtk::Label,
    kapsam_simge: gtk::Image,
    kapsam_not: gtk::Label,
    metrik_akisi: gtk::FlowBox,
    sicaklik_blok: MetrikBlok,
    guc_blok: MetrikBlok,
    vram_blok: MetrikBlok,
    paylasimli_ram_blok: MetrikBlok,
    kullanim_grafik_kutu: gtk::Box,
    kullanim_grafik: gtk::DrawingArea,

    // 2. Diğer kullanım birimleri kartı (çekirdek üstte olduğu için tekrarlanmaz)
    diger_birimler_kart: gtk::Box,
    bellek_denetleyici_satir: AnahtarDegerSatir,
    video_satir: AnahtarDegerSatir,
    kodlayici_satir: AnahtarDegerSatir,
    cozucu_satir: AnahtarDegerSatir,

    // 3. Bellek (VRAM / BIOS ayrılmış RAM / Paylaşımlı RAM) doluluk çubuğu ve geçmişi kartı
    vram_kart: gtk::Box,
    vram_baslik: gtk::Label,
    vram_yuzde: gtk::Label,
    vram_cubuk: gtk::DrawingArea,
    vram_oran: Rc<Cell<f64>>,
    vram_grafik_baslik: gtk::Label,
    vram_grafik: gtk::DrawingArea,

    // 4. Sıcaklık ve Güç ayrıntıları + geçmiş grafikleri kartı
    isi_guc_kart: gtk::Box,
    nokta_sicaklik_satir: AnahtarDegerSatir,
    bellek_sicaklik_satir: AnahtarDegerSatir,
    yavaslama_satir: AnahtarDegerSatir,
    guc_siniri_satir: AnahtarDegerSatir,
    fan_satir: AnahtarDegerSatir,
    fan_devir_satir: AnahtarDegerSatir,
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
    islem_sutunlari: IslemSutunlari,
    islem_satirlari: Vec<IslemSatiri>,

    // 8. Sürücü ve Durum kartı (en altta)
    bilgi_kart: gtk::Box,
    mimari_satir: AnahtarDegerSatir,
    surucu_satir: AnahtarDegerSatir,
    kisitlama_kutu: gtk::Box,
    kisitlama_yazi: gtk::Label,
}

impl GpuGorunumu {
    pub(super) fn yeni(kimlik: String, baglam: &CizimBaglami, gecmis_sn: u64) -> (gtk::Box, Self) {
        let dil = baglam.dil;
        let m = metin(dil);
        let kok = gtk::Box::new(gtk::Orientation::Vertical, 14);

        // Uykuda kartı (güç tasarrufundaki harici kartlar için ölçüm yerine gösterilir)
        let uykuda_kart = kart_kutusu(None);
        uykuda_kart.set_visible(false);
        let uykuda_baslik_satir = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        let uykuda_ad_etiket = gtk::Label::new(None);
        uykuda_ad_etiket.set_text(m.sayfa_gpu);
        uykuda_ad_etiket.set_xalign(0.0);
        uykuda_ad_etiket.set_hexpand(true);
        uykuda_ad_etiket.set_ellipsize(pango::EllipsizeMode::End);
        uykuda_ad_etiket.add_css_class("bolum-baslik");

        let uykuda_rozet = gtk::Label::new(None);
        uykuda_rozet.set_text(m.gpu_uykuda_rozet);
        uykuda_rozet.add_css_class("durum-rozet");
        uykuda_rozet.add_css_class("durum-bilgi");
        uykuda_baslik_satir.append(&uykuda_ad_etiket);
        uykuda_baslik_satir.append(&uykuda_rozet);
        uykuda_kart.append(&uykuda_baslik_satir);

        let uykuda_aciklama = gtk::Label::new(None);
        uykuda_aciklama.set_text(m.gpu_uykuda_aciklama);
        uykuda_aciklama.set_xalign(0.0);
        uykuda_aciklama.set_wrap(true);
        uykuda_aciklama.add_css_class("soluk-yazi");
        uykuda_kart.append(&uykuda_aciklama);
        kok.append(&uykuda_kart);

        let aktif_kutu = gtk::Box::new(gtk::Orientation::Vertical, 14);
        kok.append(&aktif_kutu);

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

        let paylasimli_not = gtk::Label::new(None);
        paylasimli_not.set_text(m.gpu_paylasimli_not);
        paylasimli_not.set_xalign(0.0);
        paylasimli_not.set_wrap(true);
        paylasimli_not.add_css_class("soluk-yazi");
        paylasimli_not.set_visible(false);
        ust_kart.append(&paylasimli_not);

        let metrik_satir = gtk::Box::new(gtk::Orientation::Horizontal, 24);
        metrik_satir.set_margin_top(4);
        metrik_satir.set_margin_bottom(4);

        let yuzde_kutu = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        yuzde_kutu.set_valign(gtk::Align::Center);
        let toplam_yuzde = gtk::Label::new(None);
        toplam_yuzde.set_text("—");
        toplam_yuzde.set_xalign(0.0);
        toplam_yuzde.add_css_class("buyuk-yuzde");

        let kapsam_simge = gtk::Image::from_icon_name("dialog-information-symbolic");
        kapsam_simge.set_valign(gtk::Align::Center);
        kapsam_simge.add_css_class("soluk-yazi");
        kapsam_simge.set_tooltip_text(Some(m.gpu_kendi_surecleri_not));
        kapsam_simge.update_property(&[gtk::accessible::Property::Label(
            m.gpu_kendi_surecleri_ipucu,
        )]);
        kapsam_simge.set_visible(false);

        yuzde_kutu.append(&toplam_yuzde);
        yuzde_kutu.append(&kapsam_simge);
        metrik_satir.append(&yuzde_kutu);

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
        let paylasimli_ram_blok = MetrikBlok::yeni(m.gpu_ram_kisa);

        metrik_akisi.insert(&sicaklik_blok.kutu, -1);
        metrik_akisi.insert(&guc_blok.kutu, -1);
        metrik_akisi.insert(&vram_blok.kutu, -1);
        metrik_akisi.insert(&paylasimli_ram_blok.kutu, -1);
        flow_oge_gorunurlugu(&paylasimli_ram_blok.kutu, false);

        metrik_satir.append(&metrik_akisi);
        ust_kart.append(&metrik_satir);

        let kapsam_not = gtk::Label::new(None);
        kapsam_not.set_text(m.gpu_kendi_surecleri_not);
        kapsam_not.set_xalign(0.0);
        kapsam_not.set_wrap(true);
        kapsam_not.add_css_class("soluk-yazi");
        kapsam_not.set_visible(false);
        ust_kart.append(&kapsam_not);

        let kullanim_grafik = gtk::DrawingArea::new();
        kullanim_grafik.set_content_height(150);
        kullanim_grafik.set_hexpand(true);
        {
            let b = baglam.clone();
            let k = kimlik.clone();
            kullanim_grafik.set_draw_func(move |_area, cr, w, h| {
                let palet = RenkPaleti::al(b.palet.get(), b.koyu.get());
                let gecmis = b.gecmis.borrow();
                if let Some(gg) = gecmis.gpu_gecmisi_kimlikle(&k) {
                    let ayar = CizgiGrafikAyar::yuzde_buyuk(b.dil);
                    cizgi_grafik_ciz(cr, w, h, &[(&gg.kullanim, palet.gpu)], &ayar, &palet);
                }
            });
        }
        let (kullanim_grafik_kutu, _) =
            grafik_bolumu(m.gpu_kullanim_gecmisi, gecmis_sn, dil, &kullanim_grafik);
        ust_kart.append(&kullanim_grafik_kutu);
        aktif_kutu.append(&ust_kart);

        // 2. Diğer kullanım birimleri kartı (çekirdek kullanımı üstte olduğu için tekrarlanmaz)
        let diger_birimler_kart = kart_kutusu(Some(m.gpu_kart_diger_birimler));
        let bellek_denetleyici_satir = AnahtarDegerSatir::yeni(m.gpu_bellek_denetleyici);
        let video_satir = AnahtarDegerSatir::yeni(m.gpu_video_birimi);
        let kodlayici_satir = AnahtarDegerSatir::yeni(m.gpu_kodlayici);
        let cozucu_satir = AnahtarDegerSatir::yeni(m.gpu_cozucu);
        diger_birimler_kart.append(&bellek_denetleyici_satir.kutu);
        diger_birimler_kart.append(&video_satir.kutu);
        diger_birimler_kart.append(&kodlayici_satir.kutu);
        diger_birimler_kart.append(&cozucu_satir.kutu);
        aktif_kutu.append(&diger_birimler_kart);

        // 3. Bellek doluluk çubuğu ve geçmişi kartı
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
            let k = kimlik.clone();
            vram_grafik.set_draw_func(move |_area, cr, w, h| {
                let palet = RenkPaleti::al(b.palet.get(), b.koyu.get());
                let gecmis = b.gecmis.borrow();
                if let Some(gg) = gecmis.gpu_gecmisi_kimlikle(&k) {
                    let ayar = CizgiGrafikAyar::yuzde_buyuk(b.dil);
                    cizgi_grafik_ciz(cr, w, h, &[(&gg.vram_yuzde, palet.gpu)], &ayar, &palet);
                }
            });
        }
        let (vram_grafik_kutu, vram_grafik_baslik) =
            grafik_bolumu(m.gpu_vram_gecmisi, gecmis_sn, dil, &vram_grafik);
        vram_kart.append(&vram_grafik_kutu);
        aktif_kutu.append(&vram_kart);

        // 4. Sıcaklık ve Güç ayrıntıları
        let isi_guc_kart = kart_kutusu(Some(m.gpu_kart_isi_guc));
        let nokta_sicaklik_satir = AnahtarDegerSatir::yeni(m.gpu_sicaklik_nokta);
        let bellek_sicaklik_satir = AnahtarDegerSatir::yeni(m.gpu_sicaklik_bellek);
        let yavaslama_satir = AnahtarDegerSatir::yeni(m.gpu_yavaslama_sicakligi);
        let guc_siniri_satir = AnahtarDegerSatir::yeni(m.gpu_guc_siniri);
        let fan_satir = AnahtarDegerSatir::yeni(m.gpu_fan_hizi);
        let fan_devir_satir = AnahtarDegerSatir::yeni(m.gpu_fan_devir);
        isi_guc_kart.append(&nokta_sicaklik_satir.kutu);
        isi_guc_kart.append(&bellek_sicaklik_satir.kutu);
        isi_guc_kart.append(&yavaslama_satir.kutu);
        isi_guc_kart.append(&guc_siniri_satir.kutu);
        isi_guc_kart.append(&fan_satir.kutu);
        isi_guc_kart.append(&fan_devir_satir.kutu);

        let sicaklik_grafik = gtk::DrawingArea::new();
        sicaklik_grafik.set_content_height(95);
        sicaklik_grafik.set_hexpand(true);
        {
            let b = baglam.clone();
            let k = kimlik.clone();
            sicaklik_grafik.set_draw_func(move |_area, cr, w, h| {
                let palet = RenkPaleti::al(b.palet.get(), b.koyu.get());
                let gecmis = b.gecmis.borrow();
                if let Some(gg) = gecmis.gpu_gecmisi_kimlikle(&k) {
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
        let (sicaklik_grafik_kutu, _) =
            grafik_bolumu(m.gpu_sicaklik_gecmisi, gecmis_sn, dil, &sicaklik_grafik);
        isi_guc_kart.append(&sicaklik_grafik_kutu);

        let guc_siniri_hucre = Rc::new(Cell::new(0.0_f64));
        let guc_grafik = gtk::DrawingArea::new();
        guc_grafik.set_content_height(95);
        guc_grafik.set_hexpand(true);
        {
            let b = baglam.clone();
            let k = kimlik;
            let sinir = guc_siniri_hucre.clone();
            guc_grafik.set_draw_func(move |_area, cr, w, h| {
                let palet = RenkPaleti::al(b.palet.get(), b.koyu.get());
                let gecmis = b.gecmis.borrow();
                if let Some(gg) = gecmis.gpu_gecmisi_kimlikle(&k) {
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
        let (guc_grafik_kutu, _) = grafik_bolumu(m.gpu_guc_gecmisi, gecmis_sn, dil, &guc_grafik);
        isi_guc_kart.append(&guc_grafik_kutu);
        aktif_kutu.append(&isi_guc_kart);

        // 5. Saat hızları kartı
        let saat_kart = kart_kutusu(Some(m.gpu_kart_saat));
        let cekirdek_saat_satir = AnahtarDegerSatir::yeni(m.gpu_cekirdek_saati);
        let bellek_saat_satir = AnahtarDegerSatir::yeni(m.gpu_bellek_saati);
        let performans_satir = AnahtarDegerSatir::yeni(m.gpu_performans_durumu);
        saat_kart.append(&cekirdek_saat_satir.kutu);
        saat_kart.append(&bellek_saat_satir.kutu);
        saat_kart.append(&performans_satir.kutu);
        aktif_kutu.append(&saat_kart);

        // 6. PCIe kartı
        let pcie_kart = kart_kutusu(Some(m.gpu_kart_pcie));
        let pcie_baglanti_satir = AnahtarDegerSatir::yeni(m.gpu_baglanti);
        let pcie_gonderim_satir = AnahtarDegerSatir::yeni(m.gpu_gonderim_hizi);
        let pcie_alim_satir = AnahtarDegerSatir::yeni(m.gpu_alim_hizi);
        pcie_kart.append(&pcie_baglanti_satir.kutu);
        pcie_kart.append(&pcie_gonderim_satir.kutu);
        pcie_kart.append(&pcie_alim_satir.kutu);
        aktif_kutu.append(&pcie_kart);

        // 7. GPU kullanan işlemler kartı
        let islemler_kart = kart_kutusu(Some(m.gpu_kart_islemler));
        let islemler_liste = gtk::Box::new(gtk::Orientation::Vertical, 6);
        islemler_kart.append(&islemler_liste);
        aktif_kutu.append(&islemler_kart);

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
        aktif_kutu.append(&bilgi_kart);

        let gorunum = Self {
            uykuda_kart,
            uykuda_ad_etiket,
            aktif_kutu,
            ad_etiket,
            durum_rozet,
            paylasimli_not,
            metrik_satir,
            yuzde_kutu,
            toplam_yuzde,
            kapsam_simge,
            kapsam_not,
            metrik_akisi,
            sicaklik_blok,
            guc_blok,
            vram_blok,
            paylasimli_ram_blok,
            kullanim_grafik_kutu,
            kullanim_grafik,
            diger_birimler_kart,
            bellek_denetleyici_satir,
            video_satir,
            kodlayici_satir,
            cozucu_satir,
            vram_kart,
            vram_baslik,
            vram_yuzde,
            vram_cubuk,
            vram_oran,
            vram_grafik_baslik,
            vram_grafik,
            isi_guc_kart,
            nokta_sicaklik_satir,
            bellek_sicaklik_satir,
            yavaslama_satir,
            guc_siniri_satir,
            fan_satir,
            fan_devir_satir,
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
            islem_sutunlari: IslemSutunlari::default(),
            islem_satirlari: Vec::new(),
            bilgi_kart,
            mimari_satir,
            surucu_satir,
            kisitlama_kutu,
            kisitlama_yazi,
        };

        (kok, gorunum)
    }

    pub(super) fn guncelle(
        &mut self,
        indeks: usize,
        coklu: bool,
        gpu: &Gpu,
        ek: &GpuEki,
        ayar: &Ayar,
        dil: Dil,
    ) {
        let m = metin(dil);
        let baslik = kart_basligi(indeks, coklu, gpu, m);
        let gor = kart_gorunurlugu(gpu, ek, dil);

        if gor.uykuda_karti {
            self.uykuda_ad_etiket.set_text(&baslik);
            self.uykuda_kart.set_visible(true);
            self.aktif_kutu.set_visible(false);
            return;
        }

        self.uykuda_kart.set_visible(false);
        self.aktif_kutu.set_visible(true);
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

        // Bellek sunum planı (VRAM / BIOS ayrılmış RAM / paylaşımlı RAM)
        let bellek = bellek_planla(gpu, ek, dil);
        self.paylasimli_not.set_visible(bellek.paylasimli_not_goster);

        // 1. Üst büyük özet kartı
        let yuzde_var = match gpu.kullanim_yuzde {
            Some(v) => {
                self.toplam_yuzde.set_text(&yuzde_tamsayi(v, dil));
                self.yuzde_kutu.set_visible(true);
                self.kullanim_grafik_kutu.set_visible(true);
                true
            }
            None => {
                self.yuzde_kutu.set_visible(false);
                self.kullanim_grafik_kutu.set_visible(false);
                false
            }
        };
        let kapsam_goster = kendi_surecleri_notu_goster(gpu, ek);
        self.kapsam_simge.set_visible(kapsam_goster);
        self.kapsam_not.set_visible(kapsam_goster);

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

        match guc_metni(gpu.guc_w, ek.guc_cpu_dahil, dil) {
            Some(guc_s) => {
                self.guc_blok.deger.set_text(&guc_s);
                flow_oge_gorunurlugu(&self.guc_blok.kutu, true);
                akis_dolu = true;
            }
            None => flow_oge_gorunurlugu(&self.guc_blok.kutu, false),
        }

        match bellek.ana_bellek_blok {
            Some(b) => {
                self.vram_blok.baslik_ayarla(b.baslik);
                self.vram_blok.deger.set_text(&b.deger);
                flow_oge_gorunurlugu(&self.vram_blok.kutu, true);
                akis_dolu = true;
            }
            None => flow_oge_gorunurlugu(&self.vram_blok.kutu, false),
        }

        match bellek.paylasimli_ram_blok {
            Some(b) => {
                self.paylasimli_ram_blok.baslik_ayarla(b.baslik);
                self.paylasimli_ram_blok.deger.set_text(&b.deger);
                flow_oge_gorunurlugu(&self.paylasimli_ram_blok.kutu, true);
                akis_dolu = true;
            }
            None => flow_oge_gorunurlugu(&self.paylasimli_ram_blok.kutu, false),
        }

        self.metrik_akisi.set_visible(akis_dolu);
        self.metrik_satir.set_visible(yuzde_var || akis_dolu);

        // 2. Diğer kullanım birimleri kartı
        match gpu.bellek_denetleyici_yuzde {
            Some(v) => self.bellek_denetleyici_satir.ayarla(&yuzde_tamsayi(v, dil)),
            None => self.bellek_denetleyici_satir.gizle(),
        }
        match ek.video_yuzde {
            Some(v) => self.video_satir.ayarla(&yuzde_tamsayi(v, dil)),
            None => self.video_satir.gizle(),
        }
        match gpu.kodlayici_yuzde {
            Some(v) => self.kodlayici_satir.ayarla(&yuzde_tamsayi(v, dil)),
            None => self.kodlayici_satir.gizle(),
        }
        match gpu.cozucu_yuzde {
            Some(v) => self.cozucu_satir.ayarla(&yuzde_tamsayi(v, dil)),
            None => self.cozucu_satir.gizle(),
        }
        self.diger_birimler_kart.set_visible(gor.diger_birimler_karti);

        // 3. Bellek doluluk çubuğu ve geçmişi kartı
        match bellek.bellek_karti {
            Some(k) => {
                self.vram_baslik.set_text(k.baslik);
                self.vram_grafik_baslik.set_text(k.grafik_baslik);
                self.vram_oran.set(k.oran);
                self.vram_yuzde.set_text(&k.yuzde_metni);
            }
            None => self.vram_oran.set(0.0),
        }
        self.vram_kart.set_visible(gor.bellek_karti);

        // 4. Sıcaklık ve Güç ayrıntıları + geçmiş grafikleri kartı
        match ek.sicaklik_nokta_c {
            Some(s) => self.nokta_sicaklik_satir.ayarla(&format!("{s}°C")),
            None => self.nokta_sicaklik_satir.gizle(),
        }
        match ek.sicaklik_bellek_c {
            Some(s) => self.bellek_sicaklik_satir.ayarla(&format!("{s}°C")),
            None => self.bellek_sicaklik_satir.gizle(),
        }
        match gpu.yavaslama_sicakligi_c {
            Some(s) => self.yavaslama_satir.ayarla(&format!("{s}°C")),
            None => self.yavaslama_satir.gizle(),
        }
        match gpu.guc_siniri_w.and_then(temiz_negatif_olmayan) {
            Some(s) if s > 0.0 => {
                self.guc_siniri_hucre.set(s as f64);
                self.guc_siniri_satir.ayarla(&watt(s, dil));
            }
            _ => {
                self.guc_siniri_hucre.set(0.0);
                self.guc_siniri_satir.gizle();
            }
        }
        match gpu.fan_yuzde {
            Some(f) => self.fan_satir.ayarla(&yuzde_tamsayi(f, dil)),
            None => self.fan_satir.gizle(),
        }
        match fan_devir_metni(ek.fan_devir, m) {
            Some(d) => self.fan_devir_satir.ayarla(&d),
            None => self.fan_devir_satir.gizle(),
        }
        self.sicaklik_grafik_kutu
            .set_visible(gpu.sicaklik_c.is_some());
        self.guc_grafik_kutu
            .set_visible(gpu.guc_w.and_then(temiz_negatif_olmayan).is_some());
        self.isi_guc_kart.set_visible(gor.isi_guc_karti);

        // 5. Saat hızları kartı
        match (gpu.cekirdek_mhz, gpu.cekirdek_en_cok_mhz) {
            (Some(s), Some(mx)) => self
                .cekirdek_saat_satir
                .ayarla(&format!("{s} / {mx} MHz")),
            (Some(s), None) => self.cekirdek_saat_satir.ayarla(&format!("{s} MHz")),
            (None, Some(mx)) => {
                let mhz_s = mx.to_string();
                self.cekirdek_saat_satir
                    .ayarla(&doldur(m.gpu_en_cok_mhz, &[("mhz", &mhz_s)]));
            }
            (None, None) => self.cekirdek_saat_satir.gizle(),
        }
        match (gpu.bellek_mhz, gpu.bellek_en_cok_mhz) {
            (Some(s), Some(mx)) => self.bellek_saat_satir.ayarla(&format!("{s} / {mx} MHz")),
            (Some(s), None) => self.bellek_saat_satir.ayarla(&format!("{s} MHz")),
            (None, Some(mx)) => {
                let mhz_s = mx.to_string();
                self.bellek_saat_satir
                    .ayarla(&doldur(m.gpu_en_cok_mhz, &[("mhz", &mhz_s)]));
            }
            (None, None) => self.bellek_saat_satir.gizle(),
        }
        match gpu.performans_durumu {
            Some(p) => self.performans_satir.ayarla(&format!("P{p}")),
            None => self.performans_satir.gizle(),
        }
        self.saat_kart.set_visible(gor.saat_karti);

        // 6. PCIe kartı
        match (gpu.pcie_nesil, gpu.pcie_hat) {
            (Some(n), Some(h)) => self.pcie_baglanti_satir.ayarla(&format!("Gen {n} ×{h}")),
            (Some(n), None) => self.pcie_baglanti_satir.ayarla(&format!("Gen {n}")),
            (None, Some(h)) => self.pcie_baglanti_satir.ayarla(&format!("×{h}")),
            (None, None) => self.pcie_baglanti_satir.gizle(),
        }
        match gpu.pcie_gonderim_bayt_sn {
            Some(g) => self.pcie_gonderim_satir.ayarla(&hiz(g, dil)),
            None => self.pcie_gonderim_satir.gizle(),
        }
        match gpu.pcie_alim_bayt_sn {
            Some(a) => self.pcie_alim_satir.ayarla(&hiz(a, dil)),
            None => self.pcie_alim_satir.gizle(),
        }
        self.pcie_kart.set_visible(gor.pcie_karti);

        // 7. GPU kullanan işlemler kartı
        let eslesmis = islemleri_esle(&gpu.islemler, &ek.islemler);
        self.islemler_kart.set_visible(gor.islemler_karti);
        if gor.islemler_karti {
            let sutunlar = islem_sutunlari(&eslesmis, ek);
            self.islemleri_guncelle(&eslesmis, sutunlar, dil);
        }

        // 8. Sürücü ve Durum kartı (en altta)
        match gpu
            .mimari
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(mi) => self.mimari_satir.ayarla(mi),
            None => self.mimari_satir.gizle(),
        }
        match surucu_satiri(gpu, ek, m) {
            Some((satir_baslik, satir_deger)) => {
                self.surucu_satir.anahtar_ayarla(satir_baslik);
                self.surucu_satir.ayarla(&satir_deger);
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
        }
        self.bilgi_kart.set_visible(gor.bilgi_karti);
    }

    fn islemleri_guncelle(
        &mut self,
        islemler: &[EslesmisGpuIslem],
        sutunlar: IslemSutunlari,
        dil: Dil,
    ) {
        let m = metin(dil);
        let yeni_kimlikler: Vec<(u32, String)> =
            islemler.iter().map(|i| (i.pid, i.ad.clone())).collect();

        if self.islem_kimlikleri != yeni_kimlikler || self.islem_sutunlari != sutunlar {
            while let Some(cocuk) = self.islemler_liste.first_child() {
                self.islemler_liste.remove(&cocuk);
            }
            self.islem_satirlari.clear();
            self.islem_kimlikleri = yeni_kimlikler;
            self.islem_sutunlari = sutunlar;

            let genis_hiza = sutunlar.baslik_goster();
            if genis_hiza {
                let baslik = gtk::Box::new(gtk::Orientation::Horizontal, 10);
                let ad_b = sutun_baslik(m.gpu_islem_sutun_ad, 0.0, true, None);
                let pid_b = sutun_baslik(m.gpu_islem_sutun_pid, 1.0, false, Some(9));
                baslik.append(&ad_b);
                baslik.append(&pid_b);
                if sutunlar.yuzde {
                    baslik.append(&sutun_baslik(m.gpu_islem_sutun_yuzde, 1.0, false, Some(8)));
                }
                if sutunlar.ram {
                    baslik.append(&sutun_baslik(m.gpu_islem_sutun_ram, 1.0, false, Some(10)));
                }
                if sutunlar.vram {
                    baslik.append(&sutun_baslik(m.gpu_islem_sutun_vram, 1.0, false, Some(10)));
                }
                self.islemler_liste.append(&baslik);
            }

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
                pid_etiket.set_xalign(1.0);
                if genis_hiza {
                    pid_etiket.set_width_chars(9);
                }
                pid_etiket.add_css_class("soluk-yazi");
                pid_etiket.add_css_class("sayisal");

                let yuzde_etiket = gtk::Label::new(None);
                yuzde_etiket.set_xalign(1.0);
                yuzde_etiket.set_width_chars(8);
                yuzde_etiket.add_css_class("sayisal");
                yuzde_etiket.set_visible(sutunlar.yuzde);

                let ram_etiket = gtk::Label::new(None);
                ram_etiket.set_xalign(1.0);
                ram_etiket.set_width_chars(10);
                ram_etiket.add_css_class("sayisal");
                ram_etiket.set_visible(sutunlar.ram);

                let vram_etiket = gtk::Label::new(None);
                vram_etiket.set_xalign(1.0);
                if genis_hiza {
                    vram_etiket.set_width_chars(10);
                }
                vram_etiket.add_css_class("sayisal");
                vram_etiket.set_visible(sutunlar.vram);

                satir.append(&ad_etiket);
                satir.append(&pid_etiket);
                satir.append(&yuzde_etiket);
                satir.append(&ram_etiket);
                satir.append(&vram_etiket);
                self.islemler_liste.append(&satir);

                self.islem_satirlari.push(IslemSatiri {
                    yuzde_etiket,
                    ram_etiket,
                    vram_etiket,
                });
            }
        }

        for (satir, islem) in self.islem_satirlari.iter().zip(islemler) {
            if sutunlar.yuzde {
                let metin_s = islem
                    .kullanim_yuzde
                    .map(|y| yuzde_tamsayi(y, dil))
                    .unwrap_or_else(|| "—".to_owned());
                satir.yuzde_etiket.set_text(&metin_s);
            }
            if sutunlar.ram {
                let metin_s = islem
                    .paylasimli_bellek
                    .map(|b| bayt(b, dil))
                    .unwrap_or_else(|| "—".to_owned());
                satir.ram_etiket.set_text(&metin_s);
            }
            if sutunlar.vram {
                match islem.vram {
                    Some(v) => {
                        satir.vram_etiket.set_text(&bayt(v, dil));
                        satir.vram_etiket.set_visible(true);
                    }
                    None if sutunlar.baslik_goster() => {
                        satir.vram_etiket.set_text("—");
                        satir.vram_etiket.set_visible(true);
                    }
                    None => satir.vram_etiket.set_visible(false),
                }
            }
        }
    }

    pub(super) fn temizle(&mut self) {
        self.uykuda_kart.set_visible(false);
        self.aktif_kutu.set_visible(true);
        self.durum_rozet.guncelle(Durum::Normal);
        self.toplam_yuzde.set_text("—");
        self.sicaklik_blok.deger.set_text("—");
        self.guc_blok.deger.set_text("—");
        self.vram_blok.deger.set_text("—");
        self.paylasimli_ram_blok.deger.set_text("—");
        self.bellek_denetleyici_satir.deger.set_text("—");
        self.video_satir.deger.set_text("—");
        self.kodlayici_satir.deger.set_text("—");
        self.cozucu_satir.deger.set_text("—");
        self.vram_oran.set(0.0);
        self.vram_yuzde.set_text("—");
        self.nokta_sicaklik_satir.deger.set_text("—");
        self.bellek_sicaklik_satir.deger.set_text("—");
        self.fan_satir.deger.set_text("—");
        self.fan_devir_satir.deger.set_text("—");
        self.cekirdek_saat_satir.deger.set_text("—");
        self.bellek_saat_satir.deger.set_text("—");
        self.pcie_gonderim_satir.deger.set_text("—");
        self.pcie_alim_satir.deger.set_text("—");
    }

    pub(super) fn grafikleri_ciz(&self) {
        if !self.aktif_kutu.is_visible() {
            return;
        }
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

fn sutun_baslik(metin: &str, xalign: f32, genisle: bool, genislik: Option<i32>) -> gtk::Label {
    let etiket = gtk::Label::new(None);
    etiket.set_text(metin);
    etiket.set_xalign(xalign);
    etiket.set_hexpand(genisle);
    if let Some(w) = genislik {
        etiket.set_width_chars(w);
    }
    etiket.add_css_class("soluk-yazi");
    etiket
}

fn grafik_bolumu(
    baslik: &str,
    gecmis_sn: u64,
    dil: Dil,
    grafik: &gtk::DrawingArea,
) -> (gtk::Box, gtk::Label) {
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
    (kutu, ad)
}
