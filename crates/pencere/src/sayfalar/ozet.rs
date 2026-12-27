//! Özet sayfası: açılış ekranı.
//!
//! Üstte üç durumlu teşhis kartı (`Yetersiz veri` / `Şu yüzden yavaş` / `Her şey yolunda`),
//! altında tıklanabilir dört ana donanım kartı (İşlemci, Ekran Kartı, Bellek, Disk).
//! Tüm teşhis kuralları `ortak::teshis::olcumlerden` üzerinden yürütülür; pencerede kural
//! kopyalanmaz.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TrySendError};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use gtk::pango;
use gtk::prelude::*;

use ortak::ayar::Ayar;
use ortak::islem::proc::ProcTarayici;
use ortak::islem::uygulama::UygulamaDizini;
use ortak::islem::IslemBilgisi;
use ortak::kayit::{one_cikanlar, temiz_ad, Deger, Program};
use ortak::metin::{doldur, metin, Dil, Metin};
use ortak::olcum::{Gpu, GpuEki, Olcum, TamSatir};
use ortak::teshis::{Kanit, Olcu, Onem, Sonuc, Tur};

use crate::bicim::{bayt, hiz, oran, sicaklik, sure, temiz_sonlu, watt, yuzde_tam, yuzde_tamsayi};
use crate::grafik::{cizgi_grafik_ciz, CizgiGrafikAyar};
use crate::oyun_modu::OyunModuKarti;
use crate::renk::{
    durum_sinifi_uygula, Durum, RenkPaleti, DISK_MESGUL_KRITIK_YUZDE, DISK_MESGUL_UYARI_YUZDE,
    RAM_KRITIK_YUZDE, RAM_UYARI_YUZDE,
};
use crate::sayfalar::{
    flow_oge_gorunurlugu, kart_kutusu, sayfa_sarici, CizimBaglami, KenarGorsel, KenarOzet, Sayfa,
    SayfaGrubu,
};
use crate::teshis_durum::{ozet_durumunu_sec, OzetDurumu, TeshisTamponu, YetersizNeden};
use crate::veri::{gpu_eklerini_esle, DemoKipi};

/// Özet sayfasındaki GPU kaynak kartının metin ve durum özeti.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OzetGpuKarti {
    pub ana_deger: String,
    pub ek_bilgi: String,
    pub durum: Option<Durum>,
}

/// Özet sayfasındaki GPU kartı için `ayar.gpu_secimi` ile seçilen kartın görünümünü hesaplar.
pub fn ozet_gpu_karti_hesapla(
    gpular: &[Gpu],
    ekler: &[GpuEki],
    ayar: &Ayar,
    dil: Dil,
) -> Option<OzetGpuKarti> {
    if gpular.is_empty() {
        return None;
    }
    let m = metin(dil);
    let eslenmis = gpu_eklerini_esle(gpular, ekler);
    let secilen = ayar.gpu_secimi.sec(&eslenmis);
    let gpu = gpular.get(secilen).unwrap_or(&gpular[0]);
    let ek = eslenmis.get(secilen).unwrap_or(&eslenmis[0]);

    let kart_adi = if gpular.len() > 1 {
        let temiz = gpu.ad.trim();
        Some(if temiz.is_empty() {
            format!("GPU {secilen}")
        } else {
            temiz.to_owned()
        })
    } else {
        None
    };

    if ek.uykuda {
        return Some(OzetGpuKarti {
            ana_deger: m.gpu_uykuda_rozet.to_owned(),
            ek_bilgi: kart_adi.unwrap_or_default(),
            durum: None,
        });
    }

    let ana_deger = gpu
        .kullanim_yuzde
        .map(|k| yuzde_tamsayi(k, dil))
        .unwrap_or_else(|| m.durum_etkin.to_owned());

    let (ek_bilgi, durum) = match gpu.sicaklik_c {
        Some(s) => {
            let d = Durum::esikten(
                s as f64,
                ayar.gpu_sicaklik_uyari_c as f64,
                ayar.gpu_sicaklik_kritik_c as f64,
            );
            let sic = match d {
                Durum::Normal => format!("{s}°C"),
                _ => format!("{s}°C ({})", d.yazi(m)),
            };
            let birlesik = match kart_adi {
                Some(ad) => format!("{sic} · {ad}"),
                None => sic,
            };
            (birlesik, Some(d))
        }
        None => (kart_adi.unwrap_or_default(), None),
    };

    Some(OzetGpuKarti {
        ana_deger,
        ek_bilgi,
        durum,
    })
}

/// Teşhis neden satırının ekrana yansıyan sade görünüm verisi.
#[derive(Debug, Clone, PartialEq, Eq)]
struct NedenGorunum {
    onem: Onem,
    cumle: String,
    kanit: String,
    hedef: &'static str,
    hedef_baslik: &'static str,
}

struct NedenSatirWidget {
    onem: Onem,
    hedef: &'static str,
    hedef_baslik: &'static str,
    cumle_etiket: gtk::Label,
    kanit_etiket: gtk::Label,
}

/// Özet kaynak kartının içerikten bağımsız en küçük genişliği.
/// 1060 px pencerede (793 px içerik alanı) dört kartın iki dilde ve her durumda tek
/// satırda kalmasını, 360 px dar pencerede ise alt alta akmasını sağlar.
const OZET_KART_EN_KUCUK_GENISLIK: i32 = 164;

struct KaynakKart {
    dugme: gtk::Button,
    ana_deger: gtk::Label,
    ek_bilgi: gtk::Label,
    grafik: gtk::DrawingArea,
}

impl KaynakKart {
    fn ek_bilgi_ayarla(&self, yazi: &str, durum: Option<Durum>) {
        self.ek_bilgi.set_text(yazi);
        self.ek_bilgi.set_tooltip_text(if yazi.is_empty() || yazi == "—" {
            None
        } else {
            Some(yazi)
        });
        if let Some(d) = durum {
            durum_sinifi_uygula(&self.ek_bilgi, d);
        } else {
            for sinif in ["durum-normal", "durum-uyari", "durum-kritik", "durum-bilgi"] {
                self.ek_bilgi.remove_css_class(sinif);
            }
        }
        self.ek_bilgi.set_visible(!yazi.is_empty());
    }
}

pub struct OzetSayfasi {
    pub kok: gtk::ScrolledWindow,
    baglam: CizimBaglami,
    teshis_tamponu: Rc<RefCell<TeshisTamponu>>,
    git: Rc<dyn Fn(&str)>,
    // Üst teşhis durum kartı
    durum_baslik: gtk::Label,
    durum_rozet: gtk::Label,
    durum_aciklama: gtk::Label,
    nedenler_kutu: gtk::Box,
    neden_satirlari: Vec<NedenSatirWidget>,
    // Alt dört tıklanabilir özet kartı
    kart_izgara: gtk::FlowBox,
    cpu_kart: KaynakKart,
    gpu_kart: KaynakKart,
    bellek_kart: KaynakKart,
    disk_kart: KaynakKart,
    oyun_modu: OyunModuKarti,
    // Yalnız Özet görünürken ve CPU doluyken çalışan arka plan program tarayıcısı
    gorunur: Arc<AtomicBool>,
    cpu_yogun: Arc<AtomicBool>,
    durdur: Arc<AtomicBool>,
    program_rx: Option<Receiver<Vec<Program>>>,
    son_programlar: Vec<Program>,
    son_olcum: Option<Olcum>,
    ayar: Ayar,
}

impl OzetSayfasi {
    pub fn yeni(
        baglam: CizimBaglami,
        ayar: &Ayar,
        teshis_tamponu: Rc<RefCell<TeshisTamponu>>,
        demo: DemoKipi,
        git: Rc<dyn Fn(&str)>,
    ) -> Self {
        let dil = baglam.dil;
        let m = metin(dil);
        let icerik = gtk::Box::new(gtk::Orientation::Vertical, 16);

        // --- Üst büyük durum kartı ---
        let durum_kart = kart_kutusu(None);

        let ust_satir = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        let durum_baslik = gtk::Label::new(None);
        durum_baslik.set_text(m.ozet_durum_yetersiz);
        durum_baslik.set_xalign(0.0);
        durum_baslik.set_hexpand(true);
        durum_baslik.set_wrap(true);
        durum_baslik.add_css_class("ozet-durum-baslik");

        let durum_rozet = gtk::Label::new(None);
        durum_rozet.set_text(m.ozet_kenar_veri_bekleniyor);
        durum_rozet.set_valign(gtk::Align::Center);
        durum_rozet.add_css_class("durum-rozet");
        durum_rozet.add_css_class("durum-bilgi");

        ust_satir.append(&durum_baslik);
        ust_satir.append(&durum_rozet);
        durum_kart.append(&ust_satir);

        let durum_aciklama = gtk::Label::new(None);
        durum_aciklama.set_text(m.ajana_baglaniliyor);
        durum_aciklama.set_xalign(0.0);
        durum_aciklama.set_wrap(true);
        durum_aciklama.add_css_class("soluk-yazi");
        durum_kart.append(&durum_aciklama);

        let nedenler_kutu = gtk::Box::new(gtk::Orientation::Vertical, 8);
        nedenler_kutu.set_margin_top(4);
        nedenler_kutu.set_visible(false);
        durum_kart.append(&nedenler_kutu);

        icerik.append(&durum_kart);

        // --- Alt dört ana kaynak kartı ---
        let kart_izgara = gtk::FlowBox::new();
        kart_izgara.set_homogeneous(true);
        kart_izgara.set_vexpand(false);
        kart_izgara.set_valign(gtk::Align::Start);
        kart_izgara.set_selection_mode(gtk::SelectionMode::None);
        kart_izgara.set_column_spacing(12);
        kart_izgara.set_row_spacing(12);
        kart_izgara.set_min_children_per_line(1);
        kart_izgara.set_max_children_per_line(4);

        let cpu_kart = kaynak_karti_kur(
            m.sayfa_cpu,
            "cpu",
            m,
            git.clone(),
            baglam.clone(),
            |b, cr, w, h| {
                let palet = RenkPaleti::al(b.palet.get(), b.koyu.get());
                let g = b.gecmis.borrow();
                let ayar = CizgiGrafikAyar::mini_yuzde();
                cizgi_grafik_ciz(cr, w, h, &[(&g.cpu_toplam, palet.cpu)], &ayar, &palet);
            },
        );
        let gpu_kart = kaynak_karti_kur(
            m.sayfa_gpu,
            "gpu",
            m,
            git.clone(),
            baglam.clone(),
            |b, cr, w, h| {
                let palet = RenkPaleti::al(b.palet.get(), b.koyu.get());
                let g = b.gecmis.borrow();
                if let Some(gg) = g.gpu_gecmisi_secili() {
                    let ayar = CizgiGrafikAyar::mini_yuzde();
                    cizgi_grafik_ciz(cr, w, h, &[(&gg.kullanim, palet.gpu)], &ayar, &palet);
                }
            },
        );
        let bellek_kart = kaynak_karti_kur(
            m.sayfa_bellek,
            "bellek",
            m,
            git.clone(),
            baglam.clone(),
            |b, cr, w, h| {
                let palet = RenkPaleti::al(b.palet.get(), b.koyu.get());
                let g = b.gecmis.borrow();
                let ayar = CizgiGrafikAyar::mini_yuzde();
                cizgi_grafik_ciz(cr, w, h, &[(&g.bellek_yuzde, palet.bellek)], &ayar, &palet);
            },
        );
        let disk_kart = kaynak_karti_kur(
            m.sayfa_disk,
            "disk",
            m,
            git.clone(),
            baglam.clone(),
            |b, cr, w, h| {
                let palet = RenkPaleti::al(b.palet.get(), b.koyu.get());
                let g = b.gecmis.borrow();
                let ayar = CizgiGrafikAyar::mini_otomatik(1_000_000.0);
                cizgi_grafik_ciz(
                    cr,
                    w,
                    h,
                    &[(&g.disk_toplam_hiz, palet.disk_okuma)],
                    &ayar,
                    &palet,
                );
            },
        );

        kart_izgara.insert(&cpu_kart.dugme, -1);
        kart_izgara.insert(&gpu_kart.dugme, -1);
        kart_izgara.insert(&bellek_kart.dugme, -1);
        kart_izgara.insert(&disk_kart.dugme, -1);
        icerik.append(&kart_izgara);

        // Oyun modu kartı (servis yoksa ya da yanıt gelmeden gizli)
        let oyun_modu = OyunModuKarti::yeni(dil, demo);
        icerik.append(&oyun_modu.kok);

        let kok = sayfa_sarici(&icerik);

        let gorunur = Arc::new(AtomicBool::new(false));
        let cpu_yogun = Arc::new(AtomicBool::new(false));
        let durdur = Arc::new(AtomicBool::new(false));
        let program_rx = if demo.etkin() {
            None
        } else {
            Some(program_tarayici_baslat(
                gorunur.clone(),
                cpu_yogun.clone(),
                durdur.clone(),
            ))
        };

        Self {
            kok,
            baglam,
            teshis_tamponu,
            git,
            durum_baslik,
            durum_rozet,
            durum_aciklama,
            nedenler_kutu,
            neden_satirlari: Vec::new(),
            kart_izgara,
            cpu_kart,
            gpu_kart,
            bellek_kart,
            disk_kart,
            oyun_modu,
            gorunur,
            cpu_yogun,
            durdur,
            program_rx,
            son_programlar: Vec::new(),
            son_olcum: None,
            ayar: ayar.clone(),
        }
    }

    fn teshis_kartini_guncelle(&mut self, olcum: &Olcum, ayar: &Ayar) {
        let dil = self.baglam.dil;
        let m = metin(dil);

        let cpu_esik_yakini = ayar.teshis.cpu_doygun_yuzde.saturating_sub(15) as f32;
        let yogun = olcum.cpu.kullanim_yuzde >= cpu_esik_yakini;
        self.cpu_yogun.store(yogun, Ordering::Relaxed);
        if !yogun {
            self.son_programlar.clear();
        }
        let programlar: &[Program] = if yogun { &self.son_programlar } else { &[] };

        let durum = {
            let mut tampon = self.teshis_tamponu.borrow_mut();
            ozet_durumunu_sec(tampon.dilim(), programlar, &ayar.teshis)
        };

        match durum {
            OzetDurumu::YetersizVeri(neden) => {
                self.durum_baslik.set_text(m.ozet_durum_yetersiz);
                rozet_ayarla(&self.durum_rozet, m.ozet_kenar_veri_bekleniyor, "durum-bilgi");
                let aciklama = match neden {
                    YetersizNeden::SureYetersiz {
                        olculen_sn,
                        gereken_sn,
                    } => {
                        let olculen_s = sure(olculen_sn, dil);
                        let gereken_s = sure(gereken_sn, dil);
                        doldur(
                            m.ozet_yetersiz_sure,
                            &[("olculen", &olculen_s), ("gereken", &gereken_s)],
                        )
                    }
                    YetersizNeden::EskiAjan => m.ozet_yetersiz_eski_ajan.to_owned(),
                };
                self.durum_aciklama.set_text(&aciklama);
                self.durum_aciklama.set_visible(true);
                self.neden_satirlarini_guncelle(&[]);
            }
            OzetDurumu::Sorun(sonuclar) => {
                self.durum_baslik.set_text(m.ozet_durum_yavas);
                let en_yuksek = sonuclar
                    .iter()
                    .map(|s| s.onem)
                    .max()
                    .unwrap_or(Onem::Uyari);
                let (rozet_yazi, sinif) = onem_gorunumu(en_yuksek, m);
                rozet_ayarla(&self.durum_rozet, rozet_yazi, sinif);
                self.durum_aciklama.set_visible(false);

                let veriler: Vec<NedenGorunum> = sonuclar
                    .iter()
                    .map(|s| neden_gorunumu_olustur(s, olcum, dil, m))
                    .collect();
                self.neden_satirlarini_guncelle(&veriler);
            }
            OzetDurumu::Yolunda { bilgiler } => {
                self.durum_baslik.set_text(m.ozet_durum_yolunda);
                rozet_ayarla(&self.durum_rozet, m.ozet_kenar_yolunda, "durum-normal");
                if bilgiler.is_empty() {
                    self.durum_aciklama.set_text(m.ozet_yolunda_aciklama);
                    self.durum_aciklama.set_visible(true);
                    self.neden_satirlarini_guncelle(&[]);
                } else {
                    self.durum_aciklama.set_text(m.ozet_bilgi_aciklama);
                    self.durum_aciklama.set_visible(true);
                    let veriler: Vec<NedenGorunum> = bilgiler
                        .iter()
                        .map(|s| neden_gorunumu_olustur(s, olcum, dil, m))
                        .collect();
                    self.neden_satirlarini_guncelle(&veriler);
                }
            }
        }
    }

    /// Neden satırlarını yalnızca yapı değiştiğinde yeniden kurar; satırların sırası
    /// ve hedefleri aynıysa yalnız metinleri yerinde günceller (odak ve tıklama korunur).
    fn neden_satirlarini_guncelle(&mut self, yeni: &[NedenGorunum]) {
        if yeni.is_empty() {
            if !self.neden_satirlari.is_empty() {
                while let Some(c) = self.nedenler_kutu.first_child() {
                    self.nedenler_kutu.remove(&c);
                }
                self.neden_satirlari.clear();
            }
            self.nedenler_kutu.set_visible(false);
            return;
        }

        let ayni_yapi = self.neden_satirlari.len() == yeni.len()
            && self.neden_satirlari.iter().zip(yeni).all(|(mevcut, y)| {
                mevcut.onem == y.onem
                    && mevcut.hedef == y.hedef
                    && mevcut.hedef_baslik == y.hedef_baslik
            });

        if ayni_yapi {
            for (mevcut, y) in self.neden_satirlari.iter().zip(yeni) {
                if mevcut.cumle_etiket.text().as_str() != y.cumle {
                    mevcut.cumle_etiket.set_text(&y.cumle);
                }
                if mevcut.kanit_etiket.text().as_str() != y.kanit {
                    mevcut.kanit_etiket.set_text(&y.kanit);
                }
            }
            self.nedenler_kutu.set_visible(true);
            return;
        }

        while let Some(c) = self.nedenler_kutu.first_child() {
            self.nedenler_kutu.remove(&c);
        }
        self.neden_satirlari.clear();

        let m = metin(self.baglam.dil);
        for y in yeni {
            let satir = gtk::Box::new(gtk::Orientation::Horizontal, 10);
            satir.add_css_class("neden-satir");
            satir.set_valign(gtk::Align::Center);

            let (onem_yazi, onem_sinif) = onem_gorunumu(y.onem, m);
            let rozet = gtk::Label::new(None);
            rozet.set_text(onem_yazi);
            rozet.set_valign(gtk::Align::Center);
            rozet.add_css_class("durum-rozet");
            rozet.add_css_class(onem_sinif);

            let metin_kutu = gtk::Box::new(gtk::Orientation::Vertical, 2);
            metin_kutu.set_hexpand(true);

            let cumle_etiket = gtk::Label::new(None);
            cumle_etiket.set_text(&y.cumle);
            cumle_etiket.set_xalign(0.0);
            cumle_etiket.set_wrap(true);
            cumle_etiket.add_css_class("kenar-baslik");

            let kanit_etiket = gtk::Label::new(None);
            kanit_etiket.set_text(&y.kanit);
            kanit_etiket.set_xalign(0.0);
            kanit_etiket.set_wrap(true);
            kanit_etiket.add_css_class("soluk-yazi");
            kanit_etiket.add_css_class("sayisal");

            metin_kutu.append(&cumle_etiket);
            metin_kutu.append(&kanit_etiket);

            let dugme = gtk::Button::with_label(y.hedef_baslik);
            dugme.set_valign(gtk::Align::Center);
            let git_k = self.git.clone();
            let hedef = y.hedef;
            dugme.connect_clicked(move |_| {
                git_k(hedef);
            });

            satir.append(&rozet);
            satir.append(&metin_kutu);
            satir.append(&dugme);
            self.nedenler_kutu.append(&satir);

            self.neden_satirlari.push(NedenSatirWidget {
                onem: y.onem,
                hedef: y.hedef,
                hedef_baslik: y.hedef_baslik,
                cumle_etiket,
                kanit_etiket,
            });
        }
        self.nedenler_kutu.set_visible(true);
    }

    fn kaynak_kartlarini_guncelle(&mut self, olcum: &Olcum, gpu_ekleri: &[GpuEki], ayar: &Ayar) {
        let dil = self.baglam.dil;
        let m = metin(dil);

        // 1. CPU kartı
        self.cpu_kart
            .ana_deger
            .set_text(&yuzde_tam(olcum.cpu.kullanim_yuzde, dil));
        match olcum.cpu.sicaklik_c.and_then(temiz_sonlu) {
            Some(s) => {
                let d = Durum::esikten(
                    s as f64,
                    ayar.cpu_sicaklik_uyari_c as f64,
                    ayar.cpu_sicaklik_kritik_c as f64,
                );
                let yazi = match d {
                    Durum::Normal => sicaklik(s),
                    _ => format!("{} ({})", sicaklik(s), d.yazi(m)),
                };
                self.cpu_kart.ek_bilgi_ayarla(&yazi, Some(d));
            }
            None => {
                self.cpu_kart.ek_bilgi_ayarla("", None);
            }
        }

        // 2. GPU kartı (hiç kart yoksa FlowBoxChild ile gizlenir; kalan 3 kart 3 sütuna yayılır)
        if let Some(kart) = ozet_gpu_karti_hesapla(&olcum.gpular, gpu_ekleri, ayar, dil) {
            flow_oge_gorunurlugu(&self.gpu_kart.dugme, true);
            self.kart_izgara.set_max_children_per_line(4);
            self.gpu_kart.ana_deger.set_text(&kart.ana_deger);
            self.gpu_kart.ek_bilgi_ayarla(&kart.ek_bilgi, kart.durum);
        } else {
            flow_oge_gorunurlugu(&self.gpu_kart.dugme, false);
            self.kart_izgara.set_max_children_per_line(3);
        }

        // 3. Bellek kartı
        let ram_yuzde = oran(olcum.bellek.kullanilan, olcum.bellek.toplam) * 100.0;
        let ram_durum = Durum::esikten(ram_yuzde, RAM_UYARI_YUZDE, RAM_KRITIK_YUZDE);
        self.bellek_kart
            .ana_deger
            .set_text(&yuzde_tam(ram_yuzde as f32, dil));
        let ram_ek = if olcum.bellek.toplam > 0 {
            let temel = format!(
                "{} / {}",
                bayt(olcum.bellek.kullanilan, dil),
                bayt(olcum.bellek.toplam, dil)
            );
            match ram_durum {
                Durum::Normal => temel,
                _ => format!("{temel} ({})", ram_durum.yazi(m)),
            }
        } else {
            "—".to_owned()
        };
        self.bellek_kart.ek_bilgi_ayarla(&ram_ek, Some(ram_durum));

        // 4. Disk kartı
        let toplam_hiz: u64 = olcum.diskler.iter().fold(0_u64, |acc, d| {
            acc.saturating_add(d.okuma_bayt_sn)
                .saturating_add(d.yazma_bayt_sn)
        });
        let en_mesgul = olcum
            .diskler
            .iter()
            .map(|d| d.mesgul_yuzde)
            .filter(|v| v.is_finite())
            .fold(0.0_f32, f32::max);
        let disk_durum = Durum::esikten(
            en_mesgul as f64,
            DISK_MESGUL_UYARI_YUZDE,
            DISK_MESGUL_KRITIK_YUZDE,
        );
        self.disk_kart.ana_deger.set_text(&hiz(toplam_hiz, dil));
        let disk_ek = match disk_durum {
            Durum::Normal => format!(
                "{}: {}",
                m.disk_mesguliyet,
                yuzde_tam(en_mesgul, dil)
            ),
            _ => format!(
                "{}: {} ({})",
                m.disk_mesguliyet,
                yuzde_tam(en_mesgul, dil),
                disk_durum.yazi(m)
            ),
        };
        self.disk_kart.ek_bilgi_ayarla(&disk_ek, Some(disk_durum));

        self.grafikleri_ciz();
    }

    pub fn grafikleri_ciz(&self) {
        self.cpu_kart.grafik.queue_draw();
        if self.gpu_kart.dugme.is_visible() {
            self.gpu_kart.grafik.queue_draw();
        }
        self.bellek_kart.grafik.queue_draw();
        self.disk_kart.grafik.queue_draw();
    }
}

impl Sayfa for OzetSayfasi {
    fn kimlik(&self) -> &'static str {
        "ozet"
    }

    fn baslik(&self) -> &'static str {
        metin(self.baglam.dil).sayfa_ozet
    }

    fn grup(&self) -> SayfaGrubu {
        SayfaGrubu::Genel
    }

    fn kok(&self) -> gtk::Widget {
        self.kok.clone().upcast()
    }

    fn kenar_gorseli(&self) -> KenarGorsel {
        KenarGorsel::Simge("view-grid-symbolic")
    }

    fn baslangic_ozeti(&self) -> &'static str {
        metin(self.baglam.dil).ozet_kenar_veri_bekleniyor
    }

    fn kenar_ozeti(&self, _olcum: &Olcum, ayar: &Ayar) -> Option<KenarOzet> {
        let m = metin(self.baglam.dil);
        let durum = {
            let mut tampon = self.teshis_tamponu.borrow_mut();
            ozet_durumunu_sec(tampon.dilim(), &[], &ayar.teshis)
        };
        let ozet = match durum {
            OzetDurumu::YetersizVeri(_) => KenarOzet {
                metin: m.ozet_kenar_veri_bekleniyor.to_owned(),
                durum: None,
            },
            OzetDurumu::Yolunda { .. } => KenarOzet {
                metin: m.ozet_kenar_yolunda.to_owned(),
                durum: Some(Durum::Normal),
            },
            OzetDurumu::Sorun(nedenler) => {
                let adet = nedenler.len();
                let sayi_s = adet.to_string();
                let sablon = if adet == 1 {
                    m.ozet_kenar_neden_tekil
                } else {
                    m.ozet_kenar_neden_cogul
                };
                let en_yuksek = nedenler
                    .iter()
                    .map(|s| s.onem)
                    .max()
                    .unwrap_or(Onem::Uyari);
                let renk_durum = match en_yuksek {
                    Onem::Kritik => Durum::Kritik,
                    Onem::Uyari => Durum::Uyari,
                    Onem::Bilgi => Durum::Normal,
                };
                KenarOzet {
                    metin: doldur(sablon, &[("sayi", &sayi_s)]),
                    durum: Some(renk_durum),
                }
            }
        };
        Some(ozet)
    }

    fn goster(&mut self) {
        self.gorunur.store(true, Ordering::Relaxed);
    }

    fn gizle(&mut self) {
        self.gorunur.store(false, Ordering::Relaxed);
        self.cpu_yogun.store(false, Ordering::Relaxed);
        self.son_programlar.clear();
    }

    fn guncelle(&mut self, olcum: &Olcum, ayar: &Ayar) {
        self.ayar = ayar.clone();
        self.son_olcum = Some(olcum.clone());
        self.teshis_kartini_guncelle(olcum, ayar);
        self.kaynak_kartlarini_guncelle(olcum, &[], ayar);
    }

    fn guncelle_tam_satirdan(&mut self, satir: &TamSatir, ayar: &Ayar) {
        let olcum = &satir.satir.ajan.olcum;
        self.ayar = ayar.clone();
        self.son_olcum = Some(olcum.clone());
        self.teshis_kartini_guncelle(olcum, ayar);
        self.kaynak_kartlarini_guncelle(olcum, &satir.gpu_ekleri, ayar);
    }

    fn ciz(&self) {
        self.grafikleri_ciz();
    }

    fn temizle(&mut self) {
        let m = metin(self.baglam.dil);
        self.son_olcum = None;
        self.son_programlar.clear();
        self.cpu_yogun.store(false, Ordering::Relaxed);

        self.durum_baslik.set_text(m.ozet_durum_yetersiz);
        rozet_ayarla(&self.durum_rozet, m.ozet_kenar_veri_bekleniyor, "durum-bilgi");
        self.durum_aciklama.set_text(m.ajana_baglaniliyor);
        self.durum_aciklama.set_visible(true);
        self.neden_satirlarini_guncelle(&[]);

        for kart in [
            &self.cpu_kart,
            &self.gpu_kart,
            &self.bellek_kart,
            &self.disk_kart,
        ] {
            kart.ana_deger.set_text("—");
            kart.ek_bilgi_ayarla("—", None);
        }
        self.grafikleri_ciz();
    }

    fn periyodik_isle(&mut self) -> Option<KenarOzet> {
        self.oyun_modu.periyodik_isle();
        let mut guncel = None;
        if let Some(ref rx) = self.program_rx {
            while let Ok(liste) = rx.try_recv() {
                guncel = Some(liste);
            }
        }
        if let Some(programlar) = guncel {
            self.son_programlar = programlar;
            if self.gorunur.load(Ordering::Relaxed) {
                if let Some(olcum) = self.son_olcum.clone() {
                    let ayar = self.ayar.clone();
                    self.teshis_kartini_guncelle(&olcum, &ayar);
                }
            }
        }
        None
    }

    fn kapat(&mut self) {
        self.gorunur.store(false, Ordering::Relaxed);
        self.cpu_yogun.store(false, Ordering::Relaxed);
        self.durdur.store(true, Ordering::Relaxed);
        self.oyun_modu.kapat();
    }
}

fn kaynak_karti_kur<F>(
    baslik: &'static str,
    hedef_kimlik: &'static str,
    m: &'static Metin,
    git: Rc<dyn Fn(&str)>,
    baglam: CizimBaglami,
    ciz: F,
) -> KaynakKart
where
    F: Fn(&CizimBaglami, &gtk::cairo::Context, i32, i32) + 'static,
{
    let ic = gtk::Box::new(gtk::Orientation::Vertical, 6);
    ic.set_hexpand(true);
    // `grafik`'in `vexpand(true)` değeri kart dışına taşmasın; yalnız kartın kendi
    // yüksekliği içinde grafiği alta hizalasın.
    ic.set_vexpand(false);

    let ust = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let ad = gtk::Label::new(None);
    ad.set_text(baslik);
    ad.set_xalign(0.0);
    ad.set_hexpand(true);
    ad.set_ellipsize(pango::EllipsizeMode::End);
    ad.set_width_chars(1);
    ad.set_max_width_chars(8);
    ad.add_css_class("kart-baslik");

    let ok_simge = gtk::Image::from_icon_name("go-next-symbolic");
    ok_simge.set_pixel_size(14);
    ok_simge.add_css_class("soluk-yazi");

    ust.append(&ad);
    ust.append(&ok_simge);

    let ana_deger = gtk::Label::new(None);
    ana_deger.set_text("—");
    ana_deger.set_xalign(0.0);
    ana_deger.set_ellipsize(pango::EllipsizeMode::End);
    ana_deger.set_width_chars(1);
    ana_deger.set_max_width_chars(10);
    ana_deger.add_css_class("orta-deger");

    // En küçük/doğal genişlik kart tabanından küçük tutulur ki metin uzayınca FlowBox
    // sütun sayısı değişmesin; uzun alt yazı 2 satıra sarılır, aşarsa kısaltılır (tamı ipucunda).
    let ek_bilgi = gtk::Label::new(None);
    ek_bilgi.set_text("—");
    ek_bilgi.set_xalign(0.0);
    ek_bilgi.set_yalign(0.0);
    ek_bilgi.set_wrap(true);
    ek_bilgi.set_wrap_mode(pango::WrapMode::WordChar);
    ek_bilgi.set_lines(2);
    ek_bilgi.set_ellipsize(pango::EllipsizeMode::End);
    ek_bilgi.set_width_chars(1);
    ek_bilgi.set_max_width_chars(10);
    ek_bilgi.add_css_class("soluk-yazi");
    ek_bilgi.add_css_class("sayisal");

    let grafik = gtk::DrawingArea::new();
    grafik.set_content_height(46);
    grafik.set_hexpand(true);
    grafik.set_vexpand(true);
    grafik.set_valign(gtk::Align::End);
    grafik.set_draw_func(move |_area, cr, w, h| {
        ciz(&baglam, cr, w, h);
    });

    ic.append(&ust);
    ic.append(&ana_deger);
    ic.append(&ek_bilgi);
    ic.append(&grafik);

    let dugme = gtk::Button::new();
    dugme.set_width_request(OZET_KART_EN_KUCUK_GENISLIK);
    dugme.set_vexpand(false);
    dugme.set_child(Some(&ic));
    dugme.add_css_class("ozet-kart-dugme");
    let ipucu = doldur(m.ozet_kart_ayrinti_ipucu, &[("sayfa", baslik)]);
    dugme.set_tooltip_text(Some(&ipucu));
    dugme.update_property(&[gtk::accessible::Property::Label(&ipucu)]);
    dugme.connect_clicked(move |_| {
        git(hedef_kimlik);
    });

    KaynakKart {
        dugme,
        ana_deger,
        ek_bilgi,
        grafik,
    }
}

fn rozet_ayarla(etiket: &gtk::Label, yazi: &str, sinif: &str) {
    etiket.set_text(yazi);
    for eski in ["durum-normal", "durum-uyari", "durum-kritik", "durum-bilgi"] {
        etiket.remove_css_class(eski);
    }
    etiket.add_css_class(sinif);
}

fn onem_gorunumu(onem: Onem, m: &'static Metin) -> (&'static str, &'static str) {
    match onem {
        Onem::Bilgi => (m.ozet_onem_bilgi, "durum-bilgi"),
        Onem::Uyari => (m.ozet_onem_uyari, "durum-uyari"),
        Onem::Kritik => (m.ozet_onem_kritik, "durum-kritik"),
    }
}

fn neden_gorunumu_olustur(
    sonuc: &Sonuc,
    olcum: &Olcum,
    dil: Dil,
    m: &'static Metin,
) -> NedenGorunum {
    let kart_adi = if olcum.gpular.len() > 1 {
        sonuc.gpu.map(|i| {
            olcum
                .gpular
                .get(i)
                .map(|g| g.ad.trim())
                .filter(|ad| !ad.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| format!("GPU {i}"))
        })
    } else {
        None
    };

    let cumle = tur_cumlesi(
        sonuc.tur,
        sonuc.program.as_deref(),
        kart_adi.as_deref(),
        m,
    );
    let kanit = kanit_metni(sonuc, dil, m);
    let hedef = hedef_sayfa(sonuc);
    let hedef_baslik = hedef_sayfa_basligi(hedef, m);

    NedenGorunum {
        onem: sonuc.onem,
        cumle,
        kanit,
        hedef,
        hedef_baslik,
    }
}

/// Her `Tur` varyantını eksiksiz çevirir (`_` kolu bilerek yoktur).
pub fn tur_cumlesi(
    tur: Tur,
    program: Option<&str>,
    kart_adi: Option<&str>,
    m: &'static Metin,
) -> String {
    match tur {
        Tur::BellekBaskisi => m.teshis_tur_bellek_baskisi.to_owned(),
        Tur::CpuIsinma => m.teshis_tur_cpu_isinma.to_owned(),
        Tur::GpuIsinma => match kart_adi {
            Some(kart) => doldur(m.teshis_tur_gpu_isinma_kart, &[("kart", kart)]),
            None => m.teshis_tur_gpu_isinma.to_owned(),
        },
        Tur::DiskBekleme => match program {
            Some(prog) if !prog.trim().is_empty() => {
                doldur(m.teshis_tur_disk_bekleme_program, &[("program", prog)])
            }
            _ => m.teshis_tur_disk_bekleme.to_owned(),
        },
        Tur::CpuDoygun => match program {
            Some(prog) if !prog.trim().is_empty() => {
                doldur(m.teshis_tur_cpu_doygun_program, &[("program", prog)])
            }
            _ => m.teshis_tur_cpu_doygun.to_owned(),
        },
        Tur::GpuGucSiniri => match kart_adi {
            Some(kart) => doldur(m.teshis_tur_gpu_guc_siniri_kart, &[("kart", kart)]),
            None => m.teshis_tur_gpu_guc_siniri.to_owned(),
        },
        Tur::GpuSiniri => match kart_adi {
            Some(kart) => doldur(m.teshis_tur_gpu_siniri_kart, &[("kart", kart)]),
            None => m.teshis_tur_gpu_siniri.to_owned(),
        },
    }
}

/// Her `Olcu` varyantını eksiksiz biçimler (`_` kolu bilerek yoktur).
pub fn olcu_bicimle(kanit: Kanit, dil: Dil, m: &'static Metin) -> String {
    match kanit.olcu {
        Olcu::IsiKismaYuzde => {
            let d = yuzde_tam(kanit.deger as f32, dil);
            doldur(m.teshis_olcu_isi_kisma, &[("deger", &d)])
        }
        Olcu::CpuSicaklikC => {
            let d = sicaklik(kanit.deger as f32);
            doldur(m.teshis_olcu_cpu_sicaklik, &[("deger", &d)])
        }
        Olcu::CpuKullanimYuzde => {
            let d = yuzde_tam(kanit.deger as f32, dil);
            doldur(m.teshis_olcu_cpu_kullanim, &[("deger", &d)])
        }
        Olcu::CpuBeklemeYuzde => {
            let d = yuzde_tam(kanit.deger as f32, dil);
            doldur(m.teshis_olcu_cpu_bekleme, &[("deger", &d)])
        }
        Olcu::ProgramCpuYuzde => {
            let d = yuzde_tam(kanit.deger as f32, dil);
            doldur(m.teshis_olcu_program_cpu, &[("deger", &d)])
        }
        Olcu::BellekBeklemeYuzde => {
            let d = yuzde_tam(kanit.deger as f32, dil);
            doldur(m.teshis_olcu_bellek_bekleme, &[("deger", &d)])
        }
        Olcu::BosBellekYuzde => {
            let d = yuzde_tam(kanit.deger as f32, dil);
            doldur(m.teshis_olcu_bos_bellek, &[("deger", &d)])
        }
        Olcu::TakasBaytSn => {
            let d = hiz(kanit.deger.max(0.0) as u64, dil);
            doldur(m.teshis_olcu_takas_hizi, &[("deger", &d)])
        }
        Olcu::DiskBeklemeYuzde => {
            let d = yuzde_tam(kanit.deger as f32, dil);
            doldur(m.teshis_olcu_disk_bekleme, &[("deger", &d)])
        }
        Olcu::DiskMesgulYuzde => {
            let d = yuzde_tam(kanit.deger as f32, dil);
            doldur(m.teshis_olcu_disk_mesgul, &[("deger", &d)])
        }
        Olcu::DiskHiziBaytSn => {
            let d = hiz(kanit.deger.max(0.0) as u64, dil);
            doldur(m.teshis_olcu_disk_hizi, &[("deger", &d)])
        }
        Olcu::GpuSicaklikC => {
            let d = sicaklik(kanit.deger as f32);
            doldur(m.teshis_olcu_gpu_sicaklik, &[("deger", &d)])
        }
        Olcu::GpuKullanimYuzde => {
            let d = yuzde_tam(kanit.deger as f32, dil);
            doldur(m.teshis_olcu_gpu_kullanim, &[("deger", &d)])
        }
        Olcu::GucKismaYuzde => {
            let d = yuzde_tam(kanit.deger as f32, dil);
            doldur(m.teshis_olcu_guc_kisma, &[("deger", &d)])
        }
        Olcu::GpuGucW => {
            let d = watt(kanit.deger as f32, dil);
            doldur(m.teshis_olcu_gpu_guc, &[("deger", &d)])
        }
        Olcu::GpuGucSiniriW => {
            let d = watt(kanit.deger as f32, dil);
            doldur(m.teshis_olcu_gpu_guc_siniri, &[("deger", &d)])
        }
    }
}

/// Bir teşhis sonucunun götüreceği hedef sayfa kimliği (`_` kolu bilerek yoktur).
pub fn hedef_sayfa(sonuc: &Sonuc) -> &'static str {
    match sonuc.tur {
        Tur::BellekBaskisi => "bellek",
        Tur::CpuIsinma => "cpu",
        Tur::CpuDoygun => {
            if sonuc.program.is_some() {
                "islemler"
            } else {
                "cpu"
            }
        }
        Tur::DiskBekleme => "disk",
        Tur::GpuIsinma | Tur::GpuGucSiniri | Tur::GpuSiniri => "gpu",
    }
}

pub fn hedef_sayfa_basligi(kimlik: &str, m: &'static Metin) -> &'static str {
    match kimlik {
        "cpu" => m.sayfa_cpu,
        "gpu" => m.sayfa_gpu,
        "bellek" => m.sayfa_bellek,
        "disk" => m.sayfa_disk,
        "islemler" => m.sayfa_islemler,
        _ => m.sayfa_ozet,
    }
}

/// Kanıt listesinden en çok 3 değer + süreyi kısa okunur diziye dönüştürür.
pub fn kanit_metni(sonuc: &Sonuc, dil: Dil, m: &'static Metin) -> String {
    let mut parcalar: Vec<String> = sonuc
        .kanit
        .iter()
        .take(3)
        .map(|&k| olcu_bicimle(k, dil, m))
        .collect();
    if sonuc.sure_sn.is_finite() && sonuc.sure_sn > 0.0 {
        parcalar.push(sure(sonuc.sure_sn.round().max(1.0) as u64, dil));
    }
    parcalar.join(", ")
}

/// `ortak::islem::IslemBilgisi` listesini `ortak::kayit::Program` ölçeğinde gruplar.
///
/// `Program::cpu` tüm işlemciler içindeki paydır (`0..=100`); aynı `comm` adına
/// sahip işlemlerin CPU ve RAM değerleri toplanır (`ajan/kara_kutu/programlar.rs` ile aynı).
pub fn islemlerden_programlar(islemler: &[IslemBilgisi]) -> Vec<Program> {
    let mut gruplar: HashMap<&str, (f64, f64)> = HashMap::new();
    for i in islemler {
        let g = gruplar.entry(&i.comm).or_default();
        g.0 += f64::from(i.cpu_yuzde);
        g.1 += i.ram_bayt as f64;
    }
    let programlar: Vec<Program> = gruplar
        .into_iter()
        .filter(|(ad, _)| !ad.trim().is_empty())
        .map(|(ad, (cpu, ram))| Program {
            ad: temiz_ad(ad, usize::MAX),
            cpu: Deger::tek(cpu),
            ram: Deger::tek(ram),
            bekleme: None,
        })
        .collect();
    one_cikanlar(programlar)
}

fn program_tarayici_baslat(
    gorunur: Arc<AtomicBool>,
    cpu_yogun: Arc<AtomicBool>,
    durdur: Arc<AtomicBool>,
) -> Receiver<Vec<Program>> {
    let (tx, rx) = mpsc::sync_channel::<Vec<Program>>(2);
    let _ = thread::Builder::new()
        .name("ozet-program-tarayici".to_owned())
        .spawn(move || {
            let uygulamalar = UygulamaDizini::default();
            let mut tarayici = ProcTarayici::yeni();
            let mut once_etkin = false;

            while !durdur.load(Ordering::Relaxed) {
                let etkin =
                    gorunur.load(Ordering::Relaxed) && cpu_yogun.load(Ordering::Relaxed);
                if !etkin {
                    if once_etkin {
                        tarayici = ProcTarayici::yeni();
                        once_etkin = false;
                    }
                    thread::sleep(Duration::from_millis(200));
                    continue;
                }

                if !once_etkin {
                    // İlk çağrı CPU farkı için başlangıç örneğini alır; boş sonuç yollamaz.
                    let _ = tarayici.tara(&uygulamalar);
                    once_etkin = true;
                    kesilebilir_uyku(Duration::from_secs(1), &gorunur, &cpu_yogun, &durdur);
                    continue;
                }

                let islemler = tarayici.tara(&uygulamalar);
                let programlar = islemlerden_programlar(&islemler);
                match tx.try_send(programlar) {
                    Ok(()) | Err(TrySendError::Full(_)) => {}
                    Err(TrySendError::Disconnected(_)) => return,
                }
                kesilebilir_uyku(Duration::from_secs(2), &gorunur, &cpu_yogun, &durdur);
            }
        });
    rx
}

fn kesilebilir_uyku(
    sure: Duration,
    gorunur: &AtomicBool,
    cpu_yogun: &AtomicBool,
    durdur: &AtomicBool,
) {
    let adim = Duration::from_millis(100);
    let mut kalan = sure;
    while !kalan.is_zero()
        && !durdur.load(Ordering::Relaxed)
        && gorunur.load(Ordering::Relaxed)
        && cpu_yogun.load(Ordering::Relaxed)
    {
        let bekle = kalan.min(adim);
        thread::sleep(bekle);
        kalan = kalan.saturating_sub(bekle);
    }
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn hedef_sayfa_eslemesi_dogru() {
        let ornek = |tur, program: Option<&str>| Sonuc {
            tur,
            onem: Onem::Uyari,
            sure_sn: 30.0,
            kanit: Vec::new(),
            program: program.map(str::to_owned),
            gpu: None,
        };
        assert_eq!(hedef_sayfa(&ornek(Tur::CpuDoygun, Some("rustc"))), "islemler");
        assert_eq!(hedef_sayfa(&ornek(Tur::CpuDoygun, None)), "cpu");
        assert_eq!(hedef_sayfa(&ornek(Tur::CpuIsinma, None)), "cpu");
        assert_eq!(hedef_sayfa(&ornek(Tur::BellekBaskisi, None)), "bellek");
        assert_eq!(hedef_sayfa(&ornek(Tur::DiskBekleme, None)), "disk");
        assert_eq!(hedef_sayfa(&ornek(Tur::GpuIsinma, None)), "gpu");
        assert_eq!(hedef_sayfa(&ornek(Tur::GpuGucSiniri, None)), "gpu");
        assert_eq!(hedef_sayfa(&ornek(Tur::GpuSiniri, None)), "gpu");
    }

    #[test]
    fn kanit_ve_tur_iki_dilde_bos_olmaz() {
        let sonuc = Sonuc {
            tur: Tur::CpuIsinma,
            onem: Onem::Kritik,
            sure_sn: 40.0,
            kanit: vec![
                Kanit {
                    olcu: Olcu::IsiKismaYuzde,
                    deger: 62.0,
                },
                Kanit {
                    olcu: Olcu::CpuSicaklikC,
                    deger: 96.0,
                },
            ],
            program: None,
            gpu: None,
        };
        let tr = kanit_metni(&sonuc, Dil::Tr, metin(Dil::Tr));
        let en = kanit_metni(&sonuc, Dil::En, metin(Dil::En));
        assert!(tr.contains("96°C"));
        assert!(tr.contains("40 sn"));
        assert!(en.contains("96°C"));
        assert!(en.contains("40s"));

        let tr_gpu = tur_cumlesi(Tur::GpuIsinma, None, Some("RTX 4090"), metin(Dil::Tr));
        assert!(tr_gpu.contains("RTX 4090"));

        // DiskBekleme programlı ve programsız iki dilde
        for dil in [Dil::Tr, Dil::En] {
            let m = metin(dil);
            let prog_ile = tur_cumlesi(Tur::DiskBekleme, Some("rsync"), None, m);
            assert!(prog_ile.contains("rsync"), "{prog_ile}");
            assert!(!prog_ile.contains('{'), "{prog_ile}");

            let prog_siz = tur_cumlesi(Tur::DiskBekleme, None, None, m);
            assert_eq!(prog_siz, m.teshis_tur_disk_bekleme);

            let bos_prog = tur_cumlesi(Tur::DiskBekleme, Some("   "), None, m);
            assert_eq!(bos_prog, m.teshis_tur_disk_bekleme);
        }
    }

    #[test]
    fn ozet_gpu_karti_secim_uyku_sicakliksiz_ve_coklu_kart_adini_islar() {
        use crate::veri::{demo_olcum_uret, DemoKipi};
        use ortak::ayar::GpuSecimi;
        use ortak::olcum::GpuSatici;

        let mut ayar = Ayar::metinden("");
        assert!(ozet_gpu_karti_hesapla(&[], &[], &ayar, Dil::Tr).is_none());

        // Normal demo: NVIDIA + Intel -> Otomatik NVIDIA seçer ve çok kartta adını yazar.
        let norm = demo_olcum_uret(3, 1_700_000_003_000, DemoKipi::Normal, Dil::Tr);
        let k_nv = ozet_gpu_karti_hesapla(
            &norm.satir.ajan.olcum.gpular,
            &norm.gpu_ekleri,
            &ayar,
            Dil::Tr,
        )
        .unwrap();
        assert!(k_nv.ana_deger.starts_with('%'));
        assert!(k_nv.ek_bilgi.contains("°C"));
        assert!(k_nv.ek_bilgi.contains("NVIDIA GeForce RTX 3060 Ti"));

        // Intel seçilince sıcaklık yok, kart adı yine görünür.
        ayar.gpu_secimi = GpuSecimi::Satici(GpuSatici::Intel);
        let k_in = ozet_gpu_karti_hesapla(
            &norm.satir.ajan.olcum.gpular,
            &norm.gpu_ekleri,
            &ayar,
            Dil::Tr,
        )
        .unwrap();
        assert!(k_in.ana_deger.starts_with('%'));
        assert!(!k_in.ek_bilgi.contains("°C"));
        assert_eq!(k_in.ek_bilgi, "Intel UHD Graphics 630");
        assert_eq!(k_in.durum, None);

        // AMD demo uykudayken (adım 24, Otomatik) -> "Uykuda" ve kart adı
        ayar.gpu_secimi = GpuSecimi::Otomatik;
        let amd = demo_olcum_uret(24, 1_700_000_024_000, DemoKipi::Amd, Dil::Tr);
        let k_uyku = ozet_gpu_karti_hesapla(
            &amd.satir.ajan.olcum.gpular,
            &amd.gpu_ekleri,
            &ayar,
            Dil::En,
        )
        .unwrap();
        assert_eq!(k_uyku.ana_deger, metin(Dil::En).gpu_uykuda_rozet);
        assert_eq!(k_uyku.ek_bilgi, "AMD Radeon RX 6700 XT");
        assert_eq!(k_uyku.durum, None);
    }

    #[test]
    fn program_gruplama_cpu_ve_ram_toplar() {
        let islem = |pid: u32, comm: &str, cpu: f32, ram: u64| IslemBilgisi {
            pid,
            baslangic_zamani: 1,
            uid: 1000,
            kullanici: "u".into(),
            comm: comm.into(),
            ad: comm.into(),
            simge: None,
            uygulama_mi: false,
            cpu_yuzde: cpu,
            ram_bayt: ram,
            disk_okuma_bayt_sn: None,
            disk_yazma_bayt_sn: None,
        };
        let liste = [
            islem(1, "rustc", 30.0, 100),
            islem(2, "rustc", 25.0, 200),
            islem(3, "bash", 1.0, 50),
        ];
        let p = islemlerden_programlar(&liste);
        assert_eq!(p[0].ad, "rustc");
        assert!((p[0].cpu.ort - 55.0).abs() < 1e-6);
        assert!((p[0].ram.ort - 300.0).abs() < 1e-6);
    }
}
