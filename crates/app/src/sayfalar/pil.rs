//! Pil sayfası: doluluk, şarj/tüketim durumu ve gücü, pil sağlığı (yıpranma),
//! oturum içi doluluk/güç grafikleri ve kapasite ayrıntıları.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use adw::prelude::*;
use gtk::pango;

use kaynaklar::pil::{Pil, PilDurumu};
use ortak::ayar::Ayar;
use ortak::metin::{doldur, metin, Dil, Metin};
use ortak::olcum::{Gpu, GpuEki, Olcum, TamSatir};

use crate::bicim::{bayt, pencere_suresi, watt, yuzde_tamsayi};
use crate::gecmis::HalkaTampon;
use crate::grafik::{cizgi_grafik_ciz, CizgiGrafikAyar};
use crate::pil::{
    arka_plan_baslat, kapasite_bicimle, pil_durumu_metni, pil_guc_metni, pilden_harici_gpu_durumu,
    saglik_yuzde_bicimle, DemoPilUretici, GpuProgramOzeti, PilHariciGpuDurumu, PilKolu,
    PilKullanilabilirlik,
};
use crate::renk::RenkPaleti;
use crate::sayfalar::{
    flow_oge_gorunurlugu, kart_kutusu, sayfa_sarici, AnahtarDegerSatir, CizimBaglami, KenarGorsel,
    KenarOzet, MetrikBlok, Sayfa, SayfaGrubu,
};

const PIL_ORNEK_ARALIGI_SN: u64 = 5;
const DEMO_YENILEME: Duration = Duration::from_secs(PIL_ORNEK_ARALIGI_SN);
const GECMIS_KAPASITE: usize = 120;
const GECMIS_PENCERE_SN: u64 = GECMIS_KAPASITE as u64 * PIL_ORNEK_ARALIGI_SN;

struct PilKarti {
    baslik_etiket: gtk::Label,
    doluluk_blok: MetrikBlok,
    durum_blok: MetrikBlok,
    guc_blok: MetrikBlok,
    saglik_blok: MetrikBlok,
    saglik_not: gtk::Label,
    doluluk_gecmis: Rc<RefCell<HalkaTampon>>,
    guc_gecmis: Rc<RefCell<HalkaTampon>>,
    doluluk_grafik_kutu: gtk::Box,
    doluluk_grafik: gtk::DrawingArea,
    guc_grafik_kutu: gtk::Box,
    guc_grafik: gtk::DrawingArea,
    gpu_kart: gtk::Box,
    gpu_baslik: gtk::Label,
    gpu_aciklama: gtk::Label,
    gpu_liste: gtk::Box,
    gpu_satir_adlari: Vec<String>,
    gpu_satir_vramlar: Vec<gtk::Label>,
    ayrinti_kutu: gtk::Box,
    tam_kapasite: AnahtarDegerSatir,
    fabrika_kapasite: AnahtarDegerSatir,
    dongu: AnahtarDegerSatir,
}

struct SayfaIci {
    dil: Dil,
    demo: bool,
    gorunur: bool,
    kullanilabilirlik: PilKullanilabilirlik,
    kol: Option<PilKolu>,
    yanit_rx: Option<Receiver<Vec<Pil>>>,
    demo_uretici: Option<DemoPilUretici>,
    son_demo_an: Option<Instant>,
    bekleyen_kenar_ozet: Option<KenarOzet>,
    okuyucu_hata: Option<String>,
    baglam: CizimBaglami,
    durum_sayfa: adw::StatusPage,
    kartlar_kutu: gtk::Box,
    pil_kimlikleri: Vec<String>,
    pil_kartlari: Vec<PilKarti>,
    son_piller: Vec<Pil>,
    son_gpular: Vec<Gpu>,
    son_gpu_ekleri: Vec<GpuEki>,
}

pub struct PilSayfasi {
    kok: gtk::ScrolledWindow,
    ic: Rc<RefCell<SayfaIci>>,
    dil: Dil,
}

impl PilSayfasi {
    pub fn yeni(baglam: CizimBaglami, demo: bool) -> Self {
        let dil = baglam.dil;
        let m = metin(dil);
        let icerik = gtk::Box::new(gtk::Orientation::Vertical, 16);

        let durum_sayfa = adw::StatusPage::builder()
            .icon_name("battery-good-symbolic")
            .title(m.pil_yukleniyor)
            .vexpand(true)
            .build();
        icerik.append(&durum_sayfa);

        let kartlar_kutu = gtk::Box::new(gtk::Orientation::Vertical, 16);
        kartlar_kutu.set_visible(false);
        icerik.append(&kartlar_kutu);

        let kok = sayfa_sarici(&icerik);

        let (kol, yanit_rx, demo_uretici, okuyucu_hata) = if demo {
            (None, None, Some(DemoPilUretici::yeni()), None)
        } else {
            match arka_plan_baslat() {
                Ok((k, rx)) => (Some(k), Some(rx), None, None),
                Err(h) => (None, None, None, Some(h)),
            }
        };

        let ic = Rc::new(RefCell::new(SayfaIci {
            dil,
            demo,
            gorunur: false,
            kullanilabilirlik: PilKullanilabilirlik::yeni(demo),
            kol,
            yanit_rx,
            demo_uretici,
            son_demo_an: None,
            bekleyen_kenar_ozet: None,
            okuyucu_hata,
            baglam,
            durum_sayfa,
            kartlar_kutu,
            pil_kimlikleri: Vec::new(),
            pil_kartlari: Vec::new(),
            son_piller: Vec::new(),
            son_gpular: Vec::new(),
            son_gpu_ekleri: Vec::new(),
        }));

        if demo {
            if let Ok(mut d) = ic.try_borrow_mut() {
                let ozet = d.demo_adim_uret();
                d.bekleyen_kenar_ozet = ozet;
            }
        }

        Self { kok, ic, dil }
    }
}

impl Sayfa for PilSayfasi {
    fn kimlik(&self) -> &'static str {
        "pil"
    }

    fn baslik(&self) -> &'static str {
        metin(self.dil).sayfa_pil
    }

    fn grup(&self) -> SayfaGrubu {
        SayfaGrubu::Donanim
    }

    fn kullanilabilir(&self, _son_olcum: Option<&Olcum>) -> bool {
        self.ic
            .try_borrow()
            .is_ok_and(|ic| ic.kullanilabilirlik.kenar_gorunur())
    }

    fn baslangicta_acilabilir(&self) -> bool {
        true
    }

    fn kok(&self) -> gtk::Widget {
        self.kok.clone().upcast()
    }

    fn kenar_gorseli(&self) -> KenarGorsel {
        KenarGorsel::Simge("battery-good-symbolic")
    }

    fn baslangic_ozeti(&self) -> &'static str {
        metin(self.dil).pil_kenar_yok
    }

    fn olcum_bagimli(&self) -> bool {
        false
    }

    fn goster(&mut self) {
        if let Ok(mut ic) = self.ic.try_borrow_mut() {
            ic.gorunur = true;
            ic.kullanilabilirlik.goster();
            if let Some(ref kol) = ic.kol {
                kol.gorunurluk_ayarla(true);
                if !ic.son_piller.is_empty() {
                    ic.gorunumu_yansit();
                }
            } else if ic.demo {
                let ozet = ic.demo_adim_uret();
                ic.bekleyen_kenar_ozet = ozet;
            } else if let Some(hata) = ic.okuyucu_hata.clone() {
                ic.okuyucu_hatasi_goster(&hata);
            }
        }
    }

    fn gizle(&mut self) {
        if let Ok(mut ic) = self.ic.try_borrow_mut() {
            ic.gorunur = false;
            ic.kullanilabilirlik.gizle();
            if let Some(ref kol) = ic.kol {
                kol.gorunurluk_ayarla(false);
            }
        }
    }

    fn guncelle(&mut self, olcum: &Olcum, _ayar: &Ayar) {
        if let Ok(mut ic) = self.ic.try_borrow_mut() {
            ic.son_gpular = olcum.gpular.clone();
            ic.son_gpu_ekleri.clear();
            if ic.gorunur {
                ic.gpu_programlarini_yansit();
            }
        }
    }

    fn guncelle_tam_satirdan(&mut self, satir: &TamSatir, _ayar: &Ayar) {
        if let Ok(mut ic) = self.ic.try_borrow_mut() {
            ic.son_gpular = satir.satir.ajan.olcum.gpular.clone();
            ic.son_gpu_ekleri = satir.gpu_ekleri.clone();
            if ic.gorunur {
                ic.gpu_programlarini_yansit();
            }
        }
    }

    fn temizle(&mut self) {
        if let Ok(mut ic) = self.ic.try_borrow_mut() {
            ic.son_gpular.clear();
            ic.son_gpu_ekleri.clear();
            ic.gpu_programlarini_yansit();
        }
    }

    fn ciz(&self) {
        if let Ok(ic) = self.ic.try_borrow() {
            for kart in &ic.pil_kartlari {
                kart.doluluk_grafik.queue_draw();
                kart.guc_grafik.queue_draw();
            }
        }
    }

    fn periyodik_isle(&mut self) -> Option<KenarOzet> {
        let mut ic = self.ic.try_borrow_mut().ok()?;
        if ic.demo {
            if let Some(ozet) = ic.bekleyen_kenar_ozet.take() {
                return Some(ozet);
            }
            let zaman_geldi = ic
                .son_demo_an
                .is_none_or(|t| t.elapsed() >= DEMO_YENILEME);
            if ic.gorunur && zaman_geldi {
                return ic.demo_adim_uret();
            }
            return None;
        }

        let mut son_liste: Option<Vec<Pil>> = None;
        if let Some(ref rx) = ic.yanit_rx {
            while let Ok(p) = rx.try_recv() {
                son_liste = Some(p);
            }
        }
        if let Some(piller) = son_liste {
            return Some(ic.pilleri_uygula(&piller));
        }
        ic.bekleyen_kenar_ozet.take()
    }

    fn kapat(&mut self) {
        if let Ok(mut ic) = self.ic.try_borrow_mut() {
            ic.gorunur = false;
            if let Some(kol) = ic.kol.take() {
                kol.kapat();
            }
        }
    }
}

impl SayfaIci {
    fn demo_adim_uret(&mut self) -> Option<KenarOzet> {
        let piller = self.demo_uretici.as_mut()?.uret();
        self.son_demo_an = Some(Instant::now());
        Some(self.pilleri_uygula(&piller))
    }

    fn okuyucu_hatasi_goster(&self, hata: &str) {
        let m = metin(self.dil);
        self.kartlar_kutu.set_visible(false);
        self.durum_sayfa.set_title(m.pil_okuyucu_hata);
        self.durum_sayfa.set_description(Some(hata));
        self.durum_sayfa.set_visible(true);
    }

    fn pilleri_uygula(&mut self, piller: &[Pil]) -> KenarOzet {
        let dil = self.dil;
        let m = metin(dil);
        self.kullanilabilirlik.okuma_sonucu(piller.len());
        self.son_piller = piller.to_vec();
        let ozet = kenar_ozeti_olustur(piller, dil, m);

        if piller.is_empty() {
            self.kartlar_kutu.set_visible(false);
            self.durum_sayfa.set_title(m.pil_bos_baslik);
            self.durum_sayfa.set_description(Some(m.pil_bos_aciklama));
            self.durum_sayfa.set_visible(true);
            return ozet;
        }

        let kimlikler_degisti = piller.len() != self.pil_kimlikleri.len()
            || !piller
                .iter()
                .zip(&self.pil_kimlikleri)
                .all(|(p, ad)| p.ad == *ad);
        if kimlikler_degisti {
            let yeni_kimlikler: Vec<String> = piller.iter().map(|p| p.ad.clone()).collect();
            self.kartlari_kur(yeni_kimlikler);
        }

        // Oturum içi grafik geçmişi sayfa gizliyken de seyrek olarak birikir
        for (kart, pil) in self.pil_kartlari.iter().zip(piller) {
            if let Some(d) = pil.doluluk_yuzde {
                if let Ok(mut g) = kart.doluluk_gecmis.try_borrow_mut() {
                    g.ekle(f32::from(d));
                }
            }
            if let Some(w) = pil.guc_w.filter(|w| w.is_finite() && *w >= 0.0) {
                if let Ok(mut g) = kart.guc_gecmis.try_borrow_mut() {
                    g.ekle(w);
                }
            }
        }

        if self.gorunur {
            self.gorunumu_yansit();
        }

        ozet
    }

    fn gorunumu_yansit(&mut self) {
        if self.son_piller.is_empty() {
            return;
        }
        let dil = self.dil;
        let m = metin(dil);
        self.durum_sayfa.set_visible(false);
        self.kartlar_kutu.set_visible(true);

        let coklu = self.son_piller.len() > 1;
        for (kart, pil) in self.pil_kartlari.iter().zip(&self.son_piller) {
            kart_guncelle(kart, pil, coklu, dil, m);
        }
        self.gpu_programlarini_yansit();
    }

    fn gpu_programlarini_yansit(&mut self) {
        let dil = self.dil;
        let m = metin(dil);
        let durum = pilden_harici_gpu_durumu(
            &self.son_piller,
            &self.son_gpular,
            &self.son_gpu_ekleri,
            m.gpu_bilinmeyen_islem,
        );
        // Birden çok pil varsa aynı GPU kartını yinelememek için ilk boşalan pil kartında göster
        let hedef_indeks = match durum {
            PilHariciGpuDurumu::Gizli => None,
            PilHariciGpuDurumu::Uykuda | PilHariciGpuDurumu::Programlar(_) => self
                .son_piller
                .iter()
                .position(|p| p.durum == PilDurumu::Bosaliyor),
        };

        for (i, kart) in self.pil_kartlari.iter_mut().enumerate() {
            if hedef_indeks != Some(i) {
                kart.gpu_kart.set_visible(false);
                continue;
            }
            match &durum {
                PilHariciGpuDurumu::Gizli => kart.gpu_kart.set_visible(false),
                PilHariciGpuDurumu::Uykuda => {
                    kart.gpu_baslik.set_text(m.pil_gpu_uykuda_baslik);
                    kart.gpu_aciklama.set_text(m.pil_gpu_uykuda_not);
                    kart.gpu_aciklama.remove_css_class("soluk-yazi");
                    kart.gpu_aciklama.add_css_class("durum-normal");
                    kart.gpu_liste.set_visible(false);
                    kart.gpu_kart.set_visible(true);
                }
                PilHariciGpuDurumu::Programlar(programlar) => {
                    kart.gpu_baslik.set_text(m.pil_gpu_programlar_baslik);
                    kart.gpu_aciklama.set_text(m.pil_gpu_programlar_aciklama);
                    kart.gpu_aciklama.remove_css_class("durum-normal");
                    kart.gpu_aciklama.add_css_class("soluk-yazi");
                    gpu_program_kartini_guncelle(kart, programlar, dil);
                    kart.gpu_liste.set_visible(true);
                    kart.gpu_kart.set_visible(true);
                }
            }
        }
    }

    fn kartlari_kur(&mut self, kimlikler: Vec<String>) {
        while let Some(cocuk) = self.kartlar_kutu.first_child() {
            self.kartlar_kutu.remove(&cocuk);
        }
        self.pil_kartlari.clear();

        let dil = self.dil;
        let m = metin(dil);
        for ad in &kimlikler {
            let (kutu, kart) = pil_karti_kur(ad, &self.baglam, dil, m);
            self.kartlar_kutu.append(&kutu);
            self.pil_kartlari.push(kart);
        }
        self.pil_kimlikleri = kimlikler;
    }
}

fn pil_karti_kur(
    ad: &str,
    baglam: &CizimBaglami,
    dil: Dil,
    m: &'static Metin,
) -> (gtk::Box, PilKarti) {
    let kapsayici = gtk::Box::new(gtk::Orientation::Vertical, 16);

    // 1. Sonuç kartı
    let sonuc_kart = kart_kutusu(None);
    let baslik_etiket = gtk::Label::new(None);
    baslik_etiket.set_text(ad);
    baslik_etiket.set_xalign(0.0);
    baslik_etiket.add_css_class("bolum-baslik");
    baslik_etiket.set_visible(false);
    sonuc_kart.append(&baslik_etiket);

    let akis = gtk::FlowBox::new();
    akis.set_selection_mode(gtk::SelectionMode::None);
    akis.set_homogeneous(false);
    akis.set_column_spacing(20);
    akis.set_row_spacing(10);
    akis.set_min_children_per_line(1);
    akis.set_max_children_per_line(4);

    let doluluk_blok = MetrikBlok::yeni(m.pil_doluluk);
    let durum_blok = MetrikBlok::yeni(m.pil_durum);
    let guc_blok = MetrikBlok::yeni(m.pil_guc);
    let saglik_blok = MetrikBlok::yeni(m.pil_saglik);

    akis.insert(&doluluk_blok.kutu, -1);
    akis.insert(&durum_blok.kutu, -1);
    akis.insert(&guc_blok.kutu, -1);
    akis.insert(&saglik_blok.kutu, -1);
    sonuc_kart.append(&akis);

    let saglik_not = gtk::Label::new(None);
    saglik_not.set_xalign(0.0);
    saglik_not.set_wrap(true);
    saglik_not.add_css_class("soluk-yazi");
    saglik_not.set_visible(false);
    sonuc_kart.append(&saglik_not);
    kapsayici.append(&sonuc_kart);

    // 2. Grafikler (doluluk ve güç — başlık satırında kapsadığı süre)
    let doluluk_gecmis = Rc::new(RefCell::new(HalkaTampon::yeni(GECMIS_KAPASITE)));
    let guc_gecmis = Rc::new(RefCell::new(HalkaTampon::yeni(GECMIS_KAPASITE)));
    let sure_yazi = pencere_suresi(GECMIS_PENCERE_SN, dil);

    let doluluk_grafik_kutu = kart_kutusu(None);
    doluluk_grafik_kutu.append(&grafik_baslik_satiri(m.pil_grafik_doluluk, &sure_yazi));
    let doluluk_grafik = gtk::DrawingArea::new();
    doluluk_grafik.set_content_height(120);
    doluluk_grafik.set_hexpand(true);
    {
        let gec = doluluk_gecmis.clone();
        let koyu = baglam.koyu.clone();
        let palet_sec = baglam.palet.clone();
        doluluk_grafik.set_draw_func(move |_alan, cr, w, h| {
            let p = RenkPaleti::al(palet_sec.get(), koyu.get());
            let ayar = CizgiGrafikAyar::yuzde_buyuk(dil);
            if let Ok(t) = gec.try_borrow() {
                cizgi_grafik_ciz(cr, w, h, &[(&t, p.cpu)], &ayar, &p);
            }
        });
    }
    doluluk_grafik_kutu.append(&doluluk_grafik);
    kapsayici.append(&doluluk_grafik_kutu);

    let guc_grafik_kutu = kart_kutusu(None);
    guc_grafik_kutu.append(&grafik_baslik_satiri(m.pil_grafik_guc, &sure_yazi));
    let guc_grafik = gtk::DrawingArea::new();
    guc_grafik.set_content_height(120);
    guc_grafik.set_hexpand(true);
    {
        let gec = guc_gecmis.clone();
        let koyu = baglam.koyu.clone();
        let palet_sec = baglam.palet.clone();
        guc_grafik.set_draw_func(move |_alan, cr, w, h| {
            let p = RenkPaleti::al(palet_sec.get(), koyu.get());
            if let Ok(t) = gec.try_borrow() {
                let tavan = (t.en_buyuk() as f64).max(10.0) * 1.1;
                let ayar = CizgiGrafikAyar::otomatik_buyuk(10.0, Some(watt(tavan as f32, dil)));
                cizgi_grafik_ciz(cr, w, h, &[(&t, p.guc)], &ayar, &p);
            }
        });
    }
    guc_grafik_kutu.append(&guc_grafik);
    guc_grafik_kutu.set_visible(false);
    kapsayici.append(&guc_grafik_kutu);

    // 3. Pildeyken harici ekran kartı durumu / kullanan programlar (ayrıntılardan önce)
    let gpu_kart = kart_kutusu(None);
    let gpu_baslik = gtk::Label::new(None);
    gpu_baslik.set_text(m.pil_gpu_programlar_baslik);
    gpu_baslik.set_xalign(0.0);
    gpu_baslik.add_css_class("kart-baslik");
    gpu_kart.append(&gpu_baslik);

    let gpu_aciklama = gtk::Label::new(None);
    gpu_aciklama.set_text(m.pil_gpu_programlar_aciklama);
    gpu_aciklama.set_xalign(0.0);
    gpu_aciklama.set_wrap(true);
    gpu_aciklama.add_css_class("soluk-yazi");
    gpu_kart.append(&gpu_aciklama);

    let gpu_liste = gtk::Box::new(gtk::Orientation::Vertical, 6);
    gpu_kart.append(&gpu_liste);
    gpu_kart.set_visible(false);
    kapsayici.append(&gpu_kart);

    // 4. Ayrıntı kartı (kapasite ve döngü)
    let ayrinti_kutu = kart_kutusu(Some(m.pil_ayrinti_baslik));
    let tam_kapasite = AnahtarDegerSatir::yeni(m.pil_tam_kapasite);
    let fabrika_kapasite = AnahtarDegerSatir::yeni(m.pil_fabrika_kapasite);
    let dongu = AnahtarDegerSatir::yeni(m.pil_dongu_sayisi);
    ayrinti_kutu.append(&tam_kapasite.kutu);
    ayrinti_kutu.append(&fabrika_kapasite.kutu);
    ayrinti_kutu.append(&dongu.kutu);
    ayrinti_kutu.set_visible(false);
    kapsayici.append(&ayrinti_kutu);

    (
        kapsayici,
        PilKarti {
            baslik_etiket,
            doluluk_blok,
            durum_blok,
            guc_blok,
            saglik_blok,
            saglik_not,
            doluluk_gecmis,
            guc_gecmis,
            doluluk_grafik_kutu,
            doluluk_grafik,
            guc_grafik_kutu,
            guc_grafik,
            gpu_kart,
            gpu_baslik,
            gpu_aciklama,
            gpu_liste,
            gpu_satir_adlari: Vec::new(),
            gpu_satir_vramlar: Vec::new(),
            ayrinti_kutu,
            tam_kapasite,
            fabrika_kapasite,
            dongu,
        },
    )
}

fn kart_guncelle(kart: &PilKarti, pil: &Pil, coklu: bool, dil: Dil, m: &'static Metin) {
    kart.baslik_etiket.set_visible(coklu);

    match pil.doluluk_yuzde {
        Some(d) => {
            kart.doluluk_blok.deger.set_text(&yuzde_tamsayi(u32::from(d), dil));
            flow_oge_gorunurlugu(&kart.doluluk_blok.kutu, true);
        }
        None => flow_oge_gorunurlugu(&kart.doluluk_blok.kutu, false),
    }

    kart.durum_blok.deger.set_text(pil_durumu_metni(pil.durum, m));

    match pil.guc_w.filter(|w| w.is_finite() && *w >= 0.0) {
        Some(w) => {
            kart.guc_blok
                .deger
                .set_text(&pil_guc_metni(w, pil.durum, dil, m));
            flow_oge_gorunurlugu(&kart.guc_blok.kutu, true);
        }
        None => flow_oge_gorunurlugu(&kart.guc_blok.kutu, false),
    }

    match pil.saglik_yuzde.filter(|s| s.is_finite() && *s >= 0.0) {
        Some(s) => {
            let yuzde_s = saglik_yuzde_bicimle(s, dil);
            kart.saglik_blok.deger.set_text(&yuzde_s);
            flow_oge_gorunurlugu(&kart.saglik_blok.kutu, true);
            kart.saglik_not
                .set_text(&doldur(m.pil_saglik_aciklama, &[("yuzde", &yuzde_s)]));
            kart.saglik_not.set_visible(true);
        }
        None => {
            flow_oge_gorunurlugu(&kart.saglik_blok.kutu, false);
            kart.saglik_not.set_visible(false);
        }
    }

    let doluluk_var = kart
        .doluluk_gecmis
        .try_borrow()
        .is_ok_and(|g| g.uzunluk() > 0);
    kart.doluluk_grafik_kutu.set_visible(doluluk_var);
    if doluluk_var {
        kart.doluluk_grafik.queue_draw();
    }

    let guc_var = kart.guc_gecmis.try_borrow().is_ok_and(|g| g.uzunluk() > 0);
    kart.guc_grafik_kutu.set_visible(guc_var);
    if guc_var {
        kart.guc_grafik.queue_draw();
    }

    let mut ayrinti_var = false;
    match pil.kapasite.and_then(|k| k.tam.map(|v| (v, k.birim))) {
        Some((v, birim)) => {
            kart.tam_kapasite.ayarla(&kapasite_bicimle(v, birim, dil));
            ayrinti_var = true;
        }
        None => kart.tam_kapasite.gizle(),
    }
    match pil.kapasite.and_then(|k| k.tasarim.map(|v| (v, k.birim))) {
        Some((v, birim)) => {
            kart.fabrika_kapasite
                .ayarla(&kapasite_bicimle(v, birim, dil));
            ayrinti_var = true;
        }
        None => kart.fabrika_kapasite.gizle(),
    }
    match pil.dongu {
        Some(d) => {
            kart.dongu.ayarla(&d.to_string());
            ayrinti_var = true;
        }
        None => kart.dongu.gizle(),
    }
    kart.ayrinti_kutu.set_visible(ayrinti_var);
}

fn gpu_program_kartini_guncelle(kart: &mut PilKarti, programlar: &[GpuProgramOzeti], dil: Dil) {
    let adlar_degisti = kart.gpu_satir_adlari.len() != programlar.len()
        || !kart
            .gpu_satir_adlari
            .iter()
            .zip(programlar)
            .all(|(eski, yeni)| eski == &yeni.ad);

    if adlar_degisti {
        while let Some(cocuk) = kart.gpu_liste.first_child() {
            kart.gpu_liste.remove(&cocuk);
        }
        kart.gpu_satir_vramlar.clear();
        kart.gpu_satir_adlari = programlar.iter().map(|p| p.ad.clone()).collect();

        for prog in programlar {
            let satir = gtk::Box::new(gtk::Orientation::Horizontal, 10);

            let ad_etiket = gtk::Label::new(None);
            ad_etiket.set_text(&prog.ad);
            ad_etiket.set_xalign(0.0);
            ad_etiket.set_hexpand(true);
            ad_etiket.set_ellipsize(pango::EllipsizeMode::End);

            let vram_etiket = gtk::Label::new(None);
            vram_etiket.set_xalign(1.0);
            vram_etiket.add_css_class("soluk-yazi");
            vram_etiket.add_css_class("sayisal");
            vram_etiket.set_visible(false);

            satir.append(&ad_etiket);
            satir.append(&vram_etiket);
            kart.gpu_liste.append(&satir);
            kart.gpu_satir_vramlar.push(vram_etiket);
        }
    }

    for (etiket, prog) in kart.gpu_satir_vramlar.iter().zip(programlar) {
        match prog.vram_bayt {
            Some(v) => {
                etiket.set_text(&bayt(v, dil));
                etiket.set_visible(true);
            }
            None => etiket.set_visible(false),
        }
    }
}

fn grafik_baslik_satiri(baslik: &str, pencere: &str) -> gtk::Box {
    let satir = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let ad = gtk::Label::new(None);
    ad.set_text(baslik);
    ad.set_xalign(0.0);
    ad.set_hexpand(true);
    ad.add_css_class("kart-baslik");

    let sure = gtk::Label::new(None);
    sure.set_text(pencere);
    sure.add_css_class("soluk-yazi");

    satir.append(&ad);
    satir.append(&sure);
    satir
}

fn kenar_ozeti_olustur(piller: &[Pil], dil: Dil, m: &'static Metin) -> KenarOzet {
    let Some(ilk) = piller.first() else {
        return KenarOzet {
            metin: m.pil_kenar_yok.to_owned(),
            durum: None,
        };
    };
    let durum_s = pil_durumu_metni(ilk.durum, m);
    let metin_s = match ilk.doluluk_yuzde {
        Some(d) => format!("{} · {durum_s}", yuzde_tamsayi(u32::from(d), dil)),
        None => durum_s.to_owned(),
    };
    KenarOzet {
        metin: metin_s,
        durum: None,
    }
}
