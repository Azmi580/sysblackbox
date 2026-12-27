//! Geçmiş sayfasının ortak zaman eksenli grafikleri, seyreltme önbelleği,
//! renk noktası açıklamaları, fare tıklama/sürükleme ve klavye gezinmesi.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use gtk::{gdk, glib, pango};

use ortak::ayar::KaraKutuAyari;
use ortak::kayit::Kayit;
use ortak::metin::{doldur, metin, Dil, Metin};
use ortak::teshis::ros::RosOlayi;

use crate::bicim::{hiz, yuzde_tam};
use crate::grafik::{zaman_ekseni_ciz, zaman_grafik_ciz, ZamanGrafikAyar, ZamanSerisi};
use crate::kara_kutu::{
    bellek_yuzde, eksen_etiket_zamanlari, Aralik, KlavyeKomutu, SecimSonucu, ZamanKaydi,
};
use crate::renk::{Renk, RenkPaleti};
use crate::sayfalar::gecmis::bicimle::{
    ag_baslik_yazi, disk_baslik_yazi, eksen_zamani_bicimle, gpu_baslik_yazi, ort_tepe_yuzde,
    sicaklik_baslik_yazi,
};
use crate::sayfalar::gecmis::onbellek::SeyreltmeOnbellegi;
use crate::sayfalar::{kart_kutusu, CizimBaglami};

/// Grafiklerin paylaştığı ham veri, hazır aralık özeti ve mevcut seçim durumu.
pub struct GrafikVerisi {
    pub veri_surumu: u64,
    pub aralik: Aralik,
    pub bas_ms: u64,
    pub son_ms: u64,
    pub kayitlar: Vec<ZamanKaydi>,
    pub birlesik: Option<Kayit>,
    pub secilen_ms: Option<u64>,
    pub secim_sonucu: Option<SecimSonucu>,
    /// `(sıra, ad)` çiftleriyle eşlenen ekran kartları (aynı adlı iki kart ayrı tutulur).
    pub gpu_anahtarlari: Vec<(usize, String)>,
    pub ros_var: bool,
    pub ros_olaylari: Vec<RosOlayi>,
    pub kara_kutu_ayari: KaraKutuAyari,
}

impl GrafikVerisi {
    pub fn yeni(ayar: KaraKutuAyari) -> Self {
        Self {
            veri_surumu: 0,
            aralik: Aralik::Saat24,
            bas_ms: 0,
            son_ms: 0,
            kayitlar: Vec::new(),
            birlesik: None,
            secilen_ms: None,
            secim_sonucu: None,
            gpu_anahtarlari: Vec::new(),
            ros_var: false,
            ros_olaylari: Vec::new(),
            kara_kutu_ayari: ayar,
        }
    }
}

/// Zaman eksenli grafikleri ve altındaki tek ortak zaman eksenini yönetir.
pub struct GecmisGrafikler {
    pub kok: gtk::Box,
    cpu_deger: gtk::Label,
    gpu_bolum: gtk::Box,
    gpu_deger: gtk::Label,
    bellek_deger: gtk::Label,
    sicaklik_deger: gtk::Label,
    sicaklik_gpu_aciklama: gtk::Box,
    disk_deger: gtk::Label,
    ag_bolum: gtk::Box,
    ag_deger: gtk::Label,
    alanlar: Vec<gtk::DrawingArea>,
    noktalar: Vec<gtk::DrawingArea>,
    eksen: gtk::DrawingArea,
    onbellek: Rc<RefCell<SeyreltmeOnbellegi>>,
    dil: Dil,
}

impl GecmisGrafikler {
    pub fn yeni(
        baglam: &CizimBaglami,
        veri: Rc<RefCell<GrafikVerisi>>,
        secim_degisti: Rc<dyn Fn(Option<u64>)>,
        klavye_adim: Rc<dyn Fn(KlavyeKomutu, i32)>,
    ) -> Self {
        let dil = baglam.dil;
        let m = metin(dil);
        let kok = kart_kutusu(None);
        let onbellek = Rc::new(RefCell::new(SeyreltmeOnbellegi::default()));
        let son_genislik = Rc::new(Cell::new(400_i32));

        let ipucu = gtk::Label::new(None);
        ipucu.set_text(m.gecmis_secim_ipucu);
        ipucu.set_xalign(0.0);
        ipucu.set_wrap(true);
        ipucu.add_css_class("soluk-yazi");
        kok.append(&ipucu);

        let mut alanlar = Vec::with_capacity(5);
        let mut noktalar = Vec::with_capacity(4);

        // 1. CPU %
        let (cpu_bolum, cpu_deger, cpu_alan) = grafik_satiri_kur(
            m.gecmis_grafik_cpu,
            None,
            m,
            &veri,
            &secim_degisti,
            &klavye_adim,
            &son_genislik,
        );
        {
            let b = baglam.clone();
            let v = veri.clone();
            let onb = onbellek.clone();
            let gen = son_genislik.clone();
            cpu_alan.set_draw_func(move |_area, cr, w, h| {
                gen.set(w);
                let Ok(vr) = v.try_borrow() else { return };
                let Ok(mut ob) = onb.try_borrow_mut() else { return };
                let palet = RenkPaleti::al(b.palet.get(), b.koyu.get());
                ob.hazirla(&vr, w);
                let ayar = ZamanGrafikAyar {
                    bas_ms: vr.bas_ms,
                    son_ms: vr.son_ms,
                    tavan: Some(100.0),
                    min_tavan: 100.0,
                    tavan_etiketi: Some(yuzde_tam(100.0, b.dil)),
                    secilen_ms: vr.secilen_ms,
                };
                let seri = ZamanSerisi {
                    parcalar: &ob.cpu.0,
                    renk: palet.cpu,
                    tepe_goster: ob.cpu.1,
                };
                zaman_grafik_ciz(cr, w, h, &[seri], &ayar, &palet);
            });
        }
        kok.append(&cpu_bolum);
        alanlar.push(cpu_alan);

        // 2. GPU % (kart verisi yoksa gizli)
        let (gpu_bolum, gpu_deger, gpu_alan) = grafik_satiri_kur(
            m.gecmis_grafik_gpu,
            None,
            m,
            &veri,
            &secim_degisti,
            &klavye_adim,
            &son_genislik,
        );
        gpu_bolum.set_visible(false);
        {
            let b = baglam.clone();
            let v = veri.clone();
            let onb = onbellek.clone();
            gpu_alan.set_draw_func(move |_area, cr, w, h| {
                let Ok(vr) = v.try_borrow() else { return };
                let Ok(mut ob) = onb.try_borrow_mut() else { return };
                let palet = RenkPaleti::al(b.palet.get(), b.koyu.get());
                ob.hazirla(&vr, w);
                let renkler = gpu_seri_renkleri(&palet);
                let seriler: Vec<ZamanSerisi<'_>> = ob
                    .gpular
                    .iter()
                    .enumerate()
                    .map(|(i, (parcalar, tepe))| ZamanSerisi {
                        parcalar,
                        renk: renkler[i % renkler.len()],
                        tepe_goster: *tepe,
                    })
                    .collect();
                let ayar = ZamanGrafikAyar {
                    bas_ms: vr.bas_ms,
                    son_ms: vr.son_ms,
                    tavan: Some(100.0),
                    min_tavan: 100.0,
                    tavan_etiketi: Some(yuzde_tam(100.0, b.dil)),
                    secilen_ms: vr.secilen_ms,
                };
                zaman_grafik_ciz(cr, w, h, &seriler, &ayar, &palet);
            });
        }
        kok.append(&gpu_bolum);
        alanlar.push(gpu_alan);

        // 3. Bellek %
        let (bellek_bolum, bellek_deger, bellek_alan) = grafik_satiri_kur(
            m.gecmis_grafik_bellek,
            None,
            m,
            &veri,
            &secim_degisti,
            &klavye_adim,
            &son_genislik,
        );
        {
            let b = baglam.clone();
            let v = veri.clone();
            let onb = onbellek.clone();
            bellek_alan.set_draw_func(move |_area, cr, w, h| {
                let Ok(vr) = v.try_borrow() else { return };
                let Ok(mut ob) = onb.try_borrow_mut() else { return };
                let palet = RenkPaleti::al(b.palet.get(), b.koyu.get());
                ob.hazirla(&vr, w);
                let ayar = ZamanGrafikAyar {
                    bas_ms: vr.bas_ms,
                    son_ms: vr.son_ms,
                    tavan: Some(100.0),
                    min_tavan: 100.0,
                    tavan_etiketi: Some(yuzde_tam(100.0, b.dil)),
                    secilen_ms: vr.secilen_ms,
                };
                let seri = ZamanSerisi {
                    parcalar: &ob.bellek.0,
                    renk: palet.bellek,
                    tepe_goster: ob.bellek.1,
                };
                zaman_grafik_ciz(cr, w, h, &[seri], &ayar, &palet);
            });
        }
        kok.append(&bellek_bolum);
        alanlar.push(bellek_alan);

        // 4. Sıcaklık (CPU + GPU, °C) — renk noktalı açıklama ile
        let sicaklik_aciklama = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        let (cpu_s_kutu, cpu_s_nokta) = renk_aciklamasi(baglam, "CPU", |p| p.sicaklik);
        let (sicaklik_gpu_aciklama, gpu_s_nokta) = renk_aciklamasi(baglam, "GPU", |p| p.gpu);
        sicaklik_gpu_aciklama.set_visible(false);
        sicaklik_aciklama.append(&cpu_s_kutu);
        sicaklik_aciklama.append(&sicaklik_gpu_aciklama);
        noktalar.push(cpu_s_nokta);
        noktalar.push(gpu_s_nokta);

        let (sicaklik_bolum, sicaklik_deger, sicaklik_alan) = grafik_satiri_kur(
            m.gecmis_grafik_sicaklik,
            Some(&sicaklik_aciklama),
            m,
            &veri,
            &secim_degisti,
            &klavye_adim,
            &son_genislik,
        );
        {
            let b = baglam.clone();
            let v = veri.clone();
            let onb = onbellek.clone();
            sicaklik_alan.set_draw_func(move |_area, cr, w, h| {
                let Ok(vr) = v.try_borrow() else { return };
                let Ok(mut ob) = onb.try_borrow_mut() else { return };
                let palet = RenkPaleti::al(b.palet.get(), b.koyu.get());
                ob.hazirla(&vr, w);
                let mut seriler = Vec::with_capacity(1 + ob.sicaklik_gpular.len());
                if !ob.sicaklik_cpu.0.is_empty() {
                    seriler.push(ZamanSerisi {
                        parcalar: &ob.sicaklik_cpu.0,
                        renk: palet.sicaklik,
                        tepe_goster: ob.sicaklik_cpu.1,
                    });
                }
                let renkler = gpu_seri_renkleri(&palet);
                for (i, (parcalar, tepe)) in ob.sicaklik_gpular.iter().enumerate() {
                    if !parcalar.is_empty() {
                        seriler.push(ZamanSerisi {
                            parcalar,
                            renk: renkler[i % renkler.len()],
                            tepe_goster: *tepe,
                        });
                    }
                }
                let ayar = ZamanGrafikAyar {
                    bas_ms: vr.bas_ms,
                    son_ms: vr.son_ms,
                    tavan: Some(110.0),
                    min_tavan: 110.0,
                    tavan_etiketi: Some("110°C".to_owned()),
                    secilen_ms: vr.secilen_ms,
                };
                zaman_grafik_ciz(cr, w, h, &seriler, &ayar, &palet);
            });
        }
        kok.append(&sicaklik_bolum);
        alanlar.push(sicaklik_alan);

        // 5. Disk (Okuma + Yazma) — renk noktalı açıklama ile
        let disk_aciklama = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        let (okuma_kutu, okuma_nokta) = renk_aciklamasi(baglam, m.disk_okuma, |p| p.disk_okuma);
        let (yazma_kutu, yazma_nokta) = renk_aciklamasi(baglam, m.disk_yazma, |p| p.disk_yazma);
        disk_aciklama.append(&okuma_kutu);
        disk_aciklama.append(&yazma_kutu);
        noktalar.push(okuma_nokta);
        noktalar.push(yazma_nokta);

        let (disk_bolum, disk_deger, disk_alan) = grafik_satiri_kur(
            m.gecmis_grafik_disk,
            Some(&disk_aciklama),
            m,
            &veri,
            &secim_degisti,
            &klavye_adim,
            &son_genislik,
        );
        {
            let b = baglam.clone();
            let v = veri.clone();
            let onb = onbellek.clone();
            disk_alan.set_draw_func(move |_area, cr, w, h| {
                let Ok(vr) = v.try_borrow() else { return };
                let Ok(mut ob) = onb.try_borrow_mut() else { return };
                let palet = RenkPaleti::al(b.palet.get(), b.koyu.get());
                ob.hazirla(&vr, w);
                let tavan = ob.disk_tavan_bayt_sn.max(1_000_000.0);
                let seriler = [
                    ZamanSerisi {
                        parcalar: &ob.disk_okuma.0,
                        renk: palet.disk_okuma,
                        tepe_goster: ob.disk_okuma.1,
                    },
                    ZamanSerisi {
                        parcalar: &ob.disk_yazma.0,
                        renk: palet.disk_yazma,
                        tepe_goster: ob.disk_yazma.1,
                    },
                ];
                let ayar = ZamanGrafikAyar {
                    bas_ms: vr.bas_ms,
                    son_ms: vr.son_ms,
                    tavan: Some(tavan),
                    min_tavan: 1_000_000.0,
                    tavan_etiketi: Some(hiz(tavan as u64, b.dil)),
                    secilen_ms: vr.secilen_ms,
                };
                zaman_grafik_ciz(cr, w, h, &seriler, &ayar, &palet);
            });
        }
        kok.append(&disk_bolum);
        alanlar.push(disk_alan);

        // 6. Ağ (İndirme + Yükleme) — kayıtta ağ verisi yoksa gizli
        let ag_aciklama = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        let (ind_kutu, ind_nokta) = renk_aciklamasi(baglam, m.ag_indirme, |p| p.disk_okuma);
        let (yuk_kutu, yuk_nokta) = renk_aciklamasi(baglam, m.ag_yukleme, |p| p.disk_yazma);
        ag_aciklama.append(&ind_kutu);
        ag_aciklama.append(&yuk_kutu);
        noktalar.push(ind_nokta);
        noktalar.push(yuk_nokta);

        let (ag_bolum, ag_deger, ag_alan) = grafik_satiri_kur(
            m.sayfa_ag,
            Some(&ag_aciklama),
            m,
            &veri,
            &secim_degisti,
            &klavye_adim,
            &son_genislik,
        );
        ag_bolum.set_visible(false);
        {
            let b = baglam.clone();
            let v = veri.clone();
            let onb = onbellek.clone();
            ag_alan.set_draw_func(move |_area, cr, w, h| {
                let Ok(vr) = v.try_borrow() else { return };
                let Ok(mut ob) = onb.try_borrow_mut() else { return };
                let palet = RenkPaleti::al(b.palet.get(), b.koyu.get());
                ob.hazirla(&vr, w);
                let tavan = ob.ag_tavan_bayt_sn.max(100_000.0);
                let seriler = [
                    ZamanSerisi {
                        parcalar: &ob.ag_indirme.0,
                        renk: palet.disk_okuma,
                        tepe_goster: ob.ag_indirme.1,
                    },
                    ZamanSerisi {
                        parcalar: &ob.ag_yukleme.0,
                        renk: palet.disk_yazma,
                        tepe_goster: ob.ag_yukleme.1,
                    },
                ];
                let ayar = ZamanGrafikAyar {
                    bas_ms: vr.bas_ms,
                    son_ms: vr.son_ms,
                    tavan: Some(tavan),
                    min_tavan: 100_000.0,
                    tavan_etiketi: Some(hiz(tavan as u64, b.dil)),
                    secilen_ms: vr.secilen_ms,
                };
                zaman_grafik_ciz(cr, w, h, &seriler, &ayar, &palet);
            });
        }
        kok.append(&ag_bolum);
        alanlar.push(ag_alan);

        // Tek ortak zaman ekseni
        let eksen = gtk::DrawingArea::new();
        eksen.set_content_height(20);
        eksen.set_hexpand(true);
        {
            let b = baglam.clone();
            let v = veri;
            eksen.set_draw_func(move |_area, cr, w, h| {
                let Ok(vr) = v.try_borrow() else { return };
                let palet = RenkPaleti::al(b.palet.get(), b.koyu.get());
                let zamanlar = eksen_etiket_zamanlari(vr.bas_ms, vr.son_ms, w);
                let m_dil = metin(b.dil);
                let etiketler: Vec<(u64, String)> = zamanlar
                    .into_iter()
                    .map(|z| (z, eksen_zamani_bicimle(z, vr.aralik, b.dil, m_dil)))
                    .collect();
                zaman_ekseni_ciz(cr, w, h, vr.bas_ms, vr.son_ms, &etiketler, &palet);
            });
        }
        kok.append(&eksen);

        Self {
            kok,
            cpu_deger,
            gpu_bolum,
            gpu_deger,
            bellek_deger,
            sicaklik_deger,
            sicaklik_gpu_aciklama,
            disk_deger,
            ag_bolum,
            ag_deger,
            alanlar,
            noktalar,
            eksen,
            onbellek,
            dil,
        }
    }

    pub fn baslik_degerlerini_guncelle(&self, veri: &GrafikVerisi) {
        let dil = self.dil;
        let m = metin(dil);
        let gpu_var = !veri.gpu_anahtarlari.is_empty();
        self.gpu_bolum.set_visible(gpu_var);
        let ag_var = veri
            .birlesik
            .as_ref()
            .is_some_and(|o| o.ag_indirme_sn.is_some() || o.ag_yukleme_sn.is_some());
        self.ag_bolum.set_visible(ag_var);
        self.sicaklik_gpu_aciklama.set_visible(
            veri.birlesik
                .as_ref()
                .is_some_and(|o| o.gpular.iter().any(|g| g.sicaklik_c.is_some())),
        );

        let secili_kayit = match veri.secim_sonucu {
            Some(SecimSonucu::Kayit(i)) => veri.kayitlar.get(i).map(|z| &z.kayit),
            _ => None,
        };
        if matches!(veri.secim_sonucu, Some(SecimSonucu::Bosluk)) {
            for etiket in [
                &self.cpu_deger,
                &self.gpu_deger,
                &self.bellek_deger,
                &self.sicaklik_deger,
                &self.disk_deger,
                &self.ag_deger,
            ] {
                etiket.set_text("—");
            }
            return;
        }

        if let Some(k) = secili_kayit {
            self.cpu_deger.set_text(
                &k.cpu
                    .map(|d| yuzde_tam(d.ort as f32, dil))
                    .unwrap_or_else(|| "—".to_owned()),
            );
            if gpu_var {
                self.gpu_deger
                    .set_text(&gpu_baslik_yazi(k, false, dil, m));
            }
            self.bellek_deger.set_text(
                &bellek_yuzde(k)
                    .map(|d| yuzde_tam(d.ort as f32, dil))
                    .unwrap_or_else(|| "—".to_owned()),
            );
            self.sicaklik_deger
                .set_text(&sicaklik_baslik_yazi(k, false));
            self.disk_deger.set_text(&disk_baslik_yazi(k, dil, m));
            if ag_var {
                self.ag_deger.set_text(&ag_baslik_yazi(k, dil));
            }
            return;
        }

        // Seçim yok: arka plan iş parçacığında bir kez hesaplanmış hazır özeti kullan
        let ozet = veri.birlesik.as_ref();
        self.cpu_deger.set_text(
            &ozet
                .and_then(|o| o.cpu)
                .map(|d| ort_tepe_yuzde(d.ort, d.tepe, dil, m))
                .unwrap_or_else(|| "—".to_owned()),
        );
        if gpu_var {
            self.gpu_deger.set_text(
                &ozet
                    .map(|o| gpu_baslik_yazi(o, true, dil, m))
                    .unwrap_or_else(|| "—".to_owned()),
            );
        }
        self.bellek_deger.set_text(
            &ozet
                .and_then(bellek_yuzde)
                .map(|d| ort_tepe_yuzde(d.ort, d.tepe, dil, m))
                .unwrap_or_else(|| "—".to_owned()),
        );
        self.sicaklik_deger.set_text(
            &ozet
                .map(|o| sicaklik_baslik_yazi(o, true))
                .unwrap_or_else(|| "—".to_owned()),
        );
        self.disk_deger.set_text(
            &ozet
                .map(|o| disk_baslik_yazi(o, dil, m))
                .unwrap_or_else(|| "—".to_owned()),
        );
        if ag_var {
            self.ag_deger.set_text(
                &ozet
                    .map(|o| ag_baslik_yazi(o, dil))
                    .unwrap_or_else(|| "—".to_owned()),
            );
        }
    }

    pub fn ciz(&self) {
        for alan in &self.alanlar {
            if alan.is_visible() {
                alan.queue_draw();
            }
        }
        for nokta in &self.noktalar {
            if nokta.is_visible() {
                nokta.queue_draw();
            }
        }
        self.eksen.queue_draw();
    }

    pub fn onbellegi_temizle(&self) {
        if let Ok(mut ob) = self.onbellek.try_borrow_mut() {
            ob.temizle();
        }
    }
}

fn renk_aciklamasi(
    baglam: &CizimBaglami,
    etiket: &str,
    renk_sec: fn(&RenkPaleti) -> Renk,
) -> (gtk::Box, gtk::DrawingArea) {
    let kutu = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    kutu.set_valign(gtk::Align::Center);

    let nokta = gtk::DrawingArea::new();
    nokta.set_content_width(10);
    nokta.set_content_height(10);
    nokta.set_valign(gtk::Align::Center);
    {
        let b = baglam.clone();
        nokta.set_draw_func(move |_area, cr, w, h| {
            let p = RenkPaleti::al(b.palet.get(), b.koyu.get());
            let r = renk_sec(&p);
            let yari = (w.min(h) as f64 / 2.0).max(1.0);
            cr.set_source_rgba(r.r, r.g, r.b, r.a);
            cr.arc(w as f64 / 2.0, h as f64 / 2.0, yari, 0.0, std::f64::consts::TAU);
            let _ = cr.fill();
        });
    }

    let ad = gtk::Label::new(None);
    ad.set_text(etiket);
    ad.add_css_class("soluk-yazi");

    kutu.append(&nokta);
    kutu.append(&ad);
    (kutu, nokta)
}

fn grafik_satiri_kur(
    ad: &'static str,
    aciklama: Option<&gtk::Box>,
    m: &'static Metin,
    veri: &Rc<RefCell<GrafikVerisi>>,
    secim_degisti: &Rc<dyn Fn(Option<u64>)>,
    klavye_adim: &Rc<dyn Fn(KlavyeKomutu, i32)>,
    son_genislik: &Rc<Cell<i32>>,
) -> (gtk::Box, gtk::Label, gtk::DrawingArea) {
    let bolum = gtk::Box::new(gtk::Orientation::Vertical, 4);

    let ust = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let baslik = gtk::Label::new(None);
    baslik.set_text(ad);
    baslik.set_xalign(0.0);
    baslik.set_ellipsize(pango::EllipsizeMode::End);
    baslik.add_css_class("kart-baslik");

    let deger = gtk::Label::new(None);
    deger.set_text("—");
    deger.set_xalign(1.0);
    deger.set_hexpand(true);
    deger.set_ellipsize(pango::EllipsizeMode::End);
    deger.add_css_class("soluk-yazi");
    deger.add_css_class("sayisal");

    ust.append(&baslik);
    ust.append(&deger);
    bolum.append(&ust);

    if let Some(alt_aciklama) = aciklama {
        bolum.append(alt_aciklama);
    }

    let alan = gtk::DrawingArea::new();
    alan.set_content_height(92);
    alan.set_hexpand(true);
    alan.set_focusable(true);
    alan.add_css_class("zaman-grafik");
    let erisebilir = doldur(m.gecmis_grafik_erisebilir, &[("ad", ad)]);
    alan.update_property(&[gtk::accessible::Property::Label(&erisebilir)]);

    // Tıklama seçimi: ödünç değeri alınıp bırakıldıktan sonra geri çağrım tetiklenir.
    let tik = gtk::GestureClick::new();
    {
        let v = veri.clone();
        let cb = secim_degisti.clone();
        let alan_k = alan.clone();
        tik.connect_pressed(move |_, _, x, _| {
            alan_k.grab_focus();
            let zaman = v
                .try_borrow()
                .ok()
                .and_then(|vr| pikselden_zaman(&vr, alan_k.width(), x));
            if let Some(z) = zaman {
                cb(Some(z));
            }
        });
    }
    alan.add_controller(tik);

    // Sol tuş basılıyken sürükleme: kaydırma hareketini çalmaz, ödünç önce bırakılır.
    let hareket = gtk::EventControllerMotion::new();
    {
        let v = veri.clone();
        let cb = secim_degisti.clone();
        let alan_k = alan.clone();
        hareket.connect_motion(move |ctrl, x, _| {
            if !ctrl
                .current_event_state()
                .contains(gdk::ModifierType::BUTTON1_MASK)
            {
                return;
            }
            let zaman = v
                .try_borrow()
                .ok()
                .and_then(|vr| pikselden_zaman(&vr, alan_k.width(), x));
            if let Some(z) = zaman {
                cb(Some(z));
            }
        });
    }
    alan.add_controller(hareket);

    let klavye = gtk::EventControllerKey::new();
    {
        let cb = klavye_adim.clone();
        let gen = son_genislik.clone();
        klavye.connect_key_pressed(move |_, tus, _, _| {
            let komut = match tus {
                gdk::Key::Left => Some(KlavyeKomutu::Sol),
                gdk::Key::Right => Some(KlavyeKomutu::Sag),
                gdk::Key::Page_Up => Some(KlavyeKomutu::SayfaYukari),
                gdk::Key::Page_Down => Some(KlavyeKomutu::SayfaAsagi),
                gdk::Key::Home => Some(KlavyeKomutu::Bas),
                gdk::Key::End => Some(KlavyeKomutu::Son),
                gdk::Key::Escape => Some(KlavyeKomutu::Temizle),
                _ => None,
            };
            if let Some(k) = komut {
                cb(k, gen.get());
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        });
    }
    alan.add_controller(klavye);

    bolum.append(&alan);
    (bolum, deger, alan)
}

fn pikselden_zaman(veri: &GrafikVerisi, genislik: i32, x: f64) -> Option<u64> {
    if genislik <= 2 || veri.son_ms <= veri.bas_ms {
        return None;
    }
    let oran = ((x - 1.0) / (genislik as f64 - 2.0)).clamp(0.0, 1.0);
    let fark = veri.son_ms - veri.bas_ms;
    Some(veri.bas_ms + (fark as f64 * oran).round() as u64)
}

fn gpu_seri_renkleri(palet: &RenkPaleti) -> [Renk; 4] {
    [palet.gpu, palet.onbellek, palet.takas, palet.guc]
}
