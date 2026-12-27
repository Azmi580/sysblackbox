//! Konteynerler sayfası (Docker / Podman): cgroup v2 tabanlı salt izleme,
//! toplam CPU canlı grafiği ve isteğe bağlı (varsayılan kapalı) Docker ad okuma.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use adw::prelude::*;
use gtk::{glib, pango};

use kaynaklar::konteyner::soket::{Durum as SoketDurumu, SoketHatasi};
use kaynaklar::konteyner::Motor;
use ortak::ayar::Ayar;
use ortak::metin::{doldur, metin, Dil, Metin};
use ortak::olcum::Olcum;

use crate::bicim::{bayt, hiz, oran, yuzde_ondalik, yuzde_tam};
use crate::gecmis::HalkaTampon;
use crate::grafik::{bolumlu_cubuk_ciz, cizgi_grafik_ciz, CizgiGrafikAyar};
use crate::konteyner::{
    arka_plan_baslat, DemoKonteynerUretici, KonteynerAnlik, KonteynerKolu, KonteynerOlayi,
    KonteynerSatirVeri, KullanilabilirlikDurumu,
};
use crate::renk::{Durum, RenkPaleti, RAM_KRITIK_YUZDE, RAM_UYARI_YUZDE};
use crate::sayfalar::{
    flow_oge_gorunurlugu, kart_kutusu, sayfa_sarici, CizimBaglami, KenarGorsel, KenarOzet,
    MetrikBlok, Sayfa, SayfaGrubu,
};

const DEMO_YENILEME: Duration = Duration::from_secs(2);

struct SatirBileseni {
    ad_etiket: gtk::Label,
    motor_etiket: gtk::Label,
    cpu_etiket: gtk::Label,
    imaj_durum_etiket: gtk::Label,
    bellek_etiket: gtk::Label,
    disk_etiket: gtk::Label,
    cubuk: gtk::DrawingArea,
    oran: Rc<Cell<f64>>,
    durum: Rc<Cell<Durum>>,
}

struct SayfaIci {
    dil: Dil,
    demo: bool,
    gorunur: bool,
    soket_acik: bool,
    anahtar_kilitli: Cell<bool>,
    kullanilabilirlik: KullanilabilirlikDurumu,
    // Arka plan veya demo kaynakları
    kol: Option<KonteynerKolu>,
    yanit_rx: Option<Receiver<KonteynerOlayi>>,
    demo_uretici: Option<DemoKonteynerUretici>,
    son_demo_an: Option<Instant>,
    bekleyen_kenar_ozet: Option<KenarOzet>,
    okuyucu_hata: Option<String>,
    // Canlı toplam CPU geçmişi
    cpu_gecmis: Rc<RefCell<HalkaTampon>>,
    // Arayüz bileşenleri
    baglam: CizimBaglami,
    durum_sayfa: adw::StatusPage,
    veri_kutu: gtk::Box,
    calisan_blok: MetrikBlok,
    cpu_blok: MetrikBlok,
    bellek_blok: MetrikBlok,
    cpu_grafik: gtk::DrawingArea,
    soket_anahtar: gtk::Switch,
    hata_kutu: gtk::Box,
    hata_etiket: gtk::Label,
    podman_not: gtk::Label,
    liste_kutu: gtk::Box,
    satir_kimlikleri: Vec<String>,
    satirlar: Vec<SatirBileseni>,
    bildir: Rc<dyn Fn(&str)>,
}

pub struct KonteynerSayfasi {
    kok: gtk::ScrolledWindow,
    ic: Rc<RefCell<SayfaIci>>,
    dil: Dil,
}

impl KonteynerSayfasi {
    pub fn yeni(
        baglam: CizimBaglami,
        ayar: &Ayar,
        demo: bool,
        bildir: Rc<dyn Fn(&str)>,
    ) -> Self {
        let dil = baglam.dil;
        let m = metin(dil);
        let icerik = gtk::Box::new(gtk::Orientation::Vertical, 16);

        let durum_sayfa = adw::StatusPage::builder()
            .icon_name("network-server-symbolic")
            .title(m.konteyner_yukleniyor)
            .vexpand(true)
            .build();
        icerik.append(&durum_sayfa);

        let veri_kutu = gtk::Box::new(gtk::Orientation::Vertical, 16);
        veri_kutu.set_visible(false);

        // 1. Sonuç kartı: çalışan sayısı, toplam CPU, toplam bellek
        let sonuc_kart = kart_kutusu(None);
        let ozet_akisi = gtk::FlowBox::new();
        ozet_akisi.set_selection_mode(gtk::SelectionMode::None);
        ozet_akisi.set_homogeneous(false);
        ozet_akisi.set_column_spacing(20);
        ozet_akisi.set_row_spacing(10);
        ozet_akisi.set_min_children_per_line(1);
        ozet_akisi.set_max_children_per_line(3);

        let calisan_blok = MetrikBlok::yeni(m.konteyner_calisan);
        let cpu_blok = MetrikBlok::yeni(m.konteyner_toplam_cpu);
        let bellek_blok = MetrikBlok::yeni(m.konteyner_toplam_bellek);
        ozet_akisi.insert(&calisan_blok.kutu, -1);
        ozet_akisi.insert(&cpu_blok.kutu, -1);
        ozet_akisi.insert(&bellek_blok.kutu, -1);
        sonuc_kart.append(&ozet_akisi);
        veri_kutu.append(&sonuc_kart);

        // 2. Grafik kartı: toplam CPU canlı çizgisi
        let kapasite = (ayar.gecmis_sn / 2).clamp(30, 300) as usize;
        let cpu_gecmis = Rc::new(RefCell::new(HalkaTampon::yeni(kapasite)));

        let grafik_kart = kart_kutusu(Some(m.konteyner_cpu_gecmisi));
        let cpu_grafik = gtk::DrawingArea::new();
        cpu_grafik.set_content_height(150);
        cpu_grafik.set_hexpand(true);
        {
            let gec = cpu_gecmis.clone();
            let koyu = baglam.koyu.clone();
            let palet_sec = baglam.palet.clone();
            cpu_grafik.set_draw_func(move |_alan, cr, w, h| {
                let p = RenkPaleti::al(palet_sec.get(), koyu.get());
                let ayar_ciz = CizgiGrafikAyar::yuzde_buyuk(dil);
                if let Ok(tampon) = gec.try_borrow() {
                    cizgi_grafik_ciz(cr, w, h, &[(&tampon, p.cpu)], &ayar_ciz, &p);
                }
            });
        }
        grafik_kart.append(&cpu_grafik);
        veri_kutu.append(&grafik_kart);

        // 3. Docker soketi ad anahtarı kartı (varsayılan kapalı; kayıtlı tercih arka planda okunur)
        let soket_kart = kart_kutusu(None);
        let soket_ust = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        let soket_baslik = gtk::Label::new(None);
        soket_baslik.set_text(m.konteyner_soket_baslik);
        soket_baslik.set_xalign(0.0);
        soket_baslik.set_hexpand(true);
        soket_baslik.set_wrap(true);
        soket_baslik.add_css_class("kenar-baslik");

        let soket_anahtar = gtk::Switch::new();
        soket_anahtar.set_valign(gtk::Align::Center);
        soket_anahtar.set_active(false);
        soket_ust.append(&soket_baslik);
        soket_ust.append(&soket_anahtar);
        soket_kart.append(&soket_ust);

        let soket_aciklama = gtk::Label::new(None);
        soket_aciklama.set_text(m.konteyner_soket_aciklama);
        soket_aciklama.set_xalign(0.0);
        soket_aciklama.set_wrap(true);
        soket_aciklama.add_css_class("soluk-yazi");
        soket_kart.append(&soket_aciklama);

        let hata_kutu = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        hata_kutu.add_css_class("kisitlama-kutu");
        hata_kutu.set_visible(false);
        let hata_etiket = gtk::Label::new(None);
        hata_etiket.set_xalign(0.0);
        hata_etiket.set_wrap(true);
        hata_etiket.set_hexpand(true);
        hata_kutu.append(&hata_etiket);
        soket_kart.append(&hata_kutu);

        let podman_not = gtk::Label::new(None);
        podman_not.set_text(m.konteyner_podman_notu);
        podman_not.set_xalign(0.0);
        podman_not.set_wrap(true);
        podman_not.add_css_class("soluk-yazi");
        podman_not.set_visible(false);
        soket_kart.append(&podman_not);

        veri_kutu.append(&soket_kart);

        // 4. Ayrıntı kartı: konteyner başına satır
        let liste_kart = kart_kutusu(Some(m.konteyner_liste_baslik));
        let liste_kutu = gtk::Box::new(gtk::Orientation::Vertical, 10);
        liste_kart.append(&liste_kutu);
        veri_kutu.append(&liste_kart);

        icerik.append(&veri_kutu);

        let kok = sayfa_sarici(&icerik);

        let (kol, yanit_rx, demo_uretici, okuyucu_hata) = if demo {
            (None, None, Some(DemoKonteynerUretici::yeni()), None)
        } else {
            match arka_plan_baslat(m) {
                Ok((k, rx)) => (Some(k), Some(rx), None, None),
                Err(h) => (None, None, None, Some(h)),
            }
        };

        let ic = Rc::new(RefCell::new(SayfaIci {
            dil,
            demo,
            gorunur: false,
            soket_acik: false,
            anahtar_kilitli: Cell::new(false),
            kullanilabilirlik: KullanilabilirlikDurumu::yeni(demo),
            kol,
            yanit_rx,
            demo_uretici,
            son_demo_an: None,
            bekleyen_kenar_ozet: None,
            okuyucu_hata,
            cpu_gecmis,
            baglam,
            durum_sayfa,
            veri_kutu,
            calisan_blok,
            cpu_blok,
            bellek_blok,
            cpu_grafik,
            soket_anahtar: soket_anahtar.clone(),
            hata_kutu,
            hata_etiket,
            podman_not,
            liste_kutu,
            satir_kimlikleri: Vec::new(),
            satirlar: Vec::new(),
            bildir,
        }));

        // Demo kipinde açılışta ilk anlığı hazırla ve kenar özetini beklemeye al
        if demo {
            if let Ok(mut d) = ic.try_borrow_mut() {
                let ozet = d.demo_adim_uret();
                d.bekleyen_kenar_ozet = ozet;
            }
        }

        {
            let ic_k = ic.clone();
            soket_anahtar.connect_state_set(move |_sw, yeni_durum| {
                let mut d = match ic_k.try_borrow_mut() {
                    Ok(g) => g,
                    Err(_) => return glib::Propagation::Proceed,
                };
                if d.anahtar_kilitli.get() {
                    return glib::Propagation::Proceed;
                }
                if d.soket_anahtari_degisti(yeni_durum) {
                    glib::Propagation::Proceed
                } else {
                    glib::Propagation::Stop
                }
            });
        }

        Self { kok, ic, dil }
    }
}

impl Sayfa for KonteynerSayfasi {
    fn kimlik(&self) -> &'static str {
        "konteyner"
    }

    fn baslik(&self) -> &'static str {
        metin(self.dil).sayfa_konteyner
    }

    fn grup(&self) -> SayfaGrubu {
        SayfaGrubu::Programlar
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
        KenarGorsel::Simge("network-server-symbolic")
    }

    fn baslangic_ozeti(&self) -> &'static str {
        metin(self.dil).konteyner_kenar_yok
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

    fn ciz(&self) {
        if let Ok(ic) = self.ic.try_borrow() {
            ic.cpu_grafik.queue_draw();
            for s in &ic.satirlar {
                s.cubuk.queue_draw();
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
            if ic.son_demo_an.is_none() {
                return ic.demo_adim_uret();
            }
            return None;
        }

        let mut son_anlik: Option<KonteynerAnlik> = None;
        let mut baslangic_ayar: Option<bool> = None;
        let mut kayit_sonuclari: Vec<(bool, Result<(), String>)> = Vec::new();
        if let Some(ref rx) = ic.yanit_rx {
            while let Ok(olay) = rx.try_recv() {
                match olay {
                    KonteynerOlayi::BaslangicAyari(acik) => baslangic_ayar = Some(acik),
                    KonteynerOlayi::Olcum(a) => son_anlik = Some(a),
                    KonteynerOlayi::SoketAyarSonucu { acik, sonuc } => {
                        kayit_sonuclari.push((acik, sonuc));
                    }
                }
            }
        }
        if let Some(acik) = baslangic_ayar {
            ic.soket_anahtarini_yansit(acik);
        }
        for (istenen, sonuc) in kayit_sonuclari {
            ic.soket_kayit_sonucunu_isle(istenen, sonuc);
        }
        if let Some(anlik) = son_anlik {
            return Some(ic.anligi_uygula(anlik));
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
    fn soket_anahtarini_yansit(&mut self, acik: bool) {
        self.soket_acik = acik;
        self.anahtar_kilitli.set(true);
        self.soket_anahtar.set_active(acik);
        self.soket_anahtar.set_state(acik);
        self.anahtar_kilitli.set(false);
    }

    fn soket_kayit_sonucunu_isle(&mut self, istenen: bool, sonuc: Result<(), String>) {
        self.soket_anahtar.set_sensitive(true);
        match sonuc {
            Ok(()) => {
                self.soket_anahtarini_yansit(istenen);
                if !istenen {
                    self.hata_kutu.set_visible(false);
                    self.podman_not.set_visible(false);
                }
            }
            Err(hata) => {
                (self.bildir)(&hata);
                let eski = self.soket_acik;
                self.soket_anahtarini_yansit(eski);
            }
        }
    }

    fn soket_anahtari_degisti(&mut self, yeni: bool) -> bool {
        if self.demo {
            self.soket_acik = yeni;
            self.demo_adim_uret();
            return true;
        }

        if let Some(ref kol) = self.kol {
            self.soket_anahtar.set_sensitive(false);
            kol.soket_kaydet_ve_ayarla(yeni);
            // Gerçek durum arka plan dosya yazımı bitince `set_state` ile güncellenir.
            return false;
        }
        false
    }

    fn demo_adim_uret(&mut self) -> Option<KenarOzet> {
        let soket = self.soket_acik;
        let anlik = self.demo_uretici.as_mut()?.uret(soket);
        self.son_demo_an = Some(Instant::now());
        Some(self.anligi_uygula(anlik))
    }

    fn okuyucu_hatasi_goster(&self, hata: &str) {
        let m = metin(self.dil);
        self.veri_kutu.set_visible(false);
        self.durum_sayfa.set_title(m.konteyner_okuyucu_hata);
        self.durum_sayfa.set_description(Some(hata));
        self.durum_sayfa.set_visible(true);
    }

    fn anligi_uygula(&mut self, anlik: KonteynerAnlik) -> KenarOzet {
        let dil = self.dil;
        let m = metin(dil);
        let adet = anlik.satirlar.len();
        self.kullanilabilirlik.okuma_sonucu(adet);

        if let Some(cpu) = anlik.toplam_cpu {
            if let Ok(mut gec) = self.cpu_gecmis.try_borrow_mut() {
                gec.ekle(cpu);
            }
        }

        let kenar_ozet = kenar_ozeti_olustur(adet, anlik.toplam_cpu, dil, m);

        if adet == 0 {
            self.veri_kutu.set_visible(false);
            self.durum_sayfa.set_title(m.konteyner_bos_baslik);
            self.durum_sayfa
                .set_description(Some(m.konteyner_bos_aciklama));
            self.durum_sayfa.set_visible(true);
            return kenar_ozet;
        }

        if !self.gorunur {
            return kenar_ozet;
        }

        self.durum_sayfa.set_visible(false);
        self.veri_kutu.set_visible(true);

        self.calisan_blok.deger.set_text(&adet.to_string());
        match anlik.toplam_cpu {
            Some(c) => self.cpu_blok.deger.set_text(&yuzde_ondalik(c, dil)),
            None => self.cpu_blok.deger.set_text("—"),
        }
        self.bellek_blok
            .deger
            .set_text(&bayt(anlik.toplam_bellek, dil));
        self.cpu_grafik.queue_draw();

        match anlik.soket_hatasi {
            Some(h) if self.soket_acik => {
                self.hata_etiket.set_text(&soket_hatasi_metni(h, m));
                self.hata_kutu.set_visible(true);
            }
            _ => self.hata_kutu.set_visible(false),
        }

        let podman_var = anlik.satirlar.iter().any(|s| s.motor == Motor::Podman);
        self.podman_not.set_visible(self.soket_acik && podman_var);

        let kimlikler_degisti = anlik.satirlar.len() != self.satir_kimlikleri.len()
            || !anlik
                .satirlar
                .iter()
                .zip(&self.satir_kimlikleri)
                .all(|(s, k)| s.kimlik == *k);
        if kimlikler_degisti {
            let yeni_kimlikler: Vec<String> =
                anlik.satirlar.iter().map(|s| s.kimlik.clone()).collect();
            self.satirlari_yeniden_kur(yeni_kimlikler);
        }

        for (bilesen, veri) in self.satirlar.iter().zip(&anlik.satirlar) {
            satir_guncelle(bilesen, veri, dil, m);
        }

        kenar_ozet
    }

    fn satirlari_yeniden_kur(&mut self, kimlikler: Vec<String>) {
        while let Some(cocuk) = self.liste_kutu.first_child() {
            self.liste_kutu.remove(&cocuk);
        }
        self.satirlar.clear();
        self.satir_kimlikleri = kimlikler;

        for i in 0..self.satir_kimlikleri.len() {
            if i > 0 {
                self.liste_kutu
                    .append(&gtk::Separator::new(gtk::Orientation::Horizontal));
            }
            let (kutu, bilesen) = satir_bileseni_kur(&self.baglam);
            self.liste_kutu.append(&kutu);
            self.satirlar.push(bilesen);
        }
    }
}

fn satir_bileseni_kur(baglam: &CizimBaglami) -> (gtk::Box, SatirBileseni) {
    let satir = gtk::Box::new(gtk::Orientation::Vertical, 4);

    let ust = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let ad_etiket = gtk::Label::new(None);
    ad_etiket.set_xalign(0.0);
    ad_etiket.set_hexpand(true);
    ad_etiket.set_ellipsize(pango::EllipsizeMode::End);
    ad_etiket.add_css_class("kenar-baslik");

    let motor_etiket = gtk::Label::new(None);
    motor_etiket.add_css_class("soluk-yazi");

    let cpu_etiket = gtk::Label::new(None);
    cpu_etiket.set_xalign(1.0);
    cpu_etiket.add_css_class("sayisal");

    ust.append(&ad_etiket);
    ust.append(&motor_etiket);
    ust.append(&cpu_etiket);
    satir.append(&ust);

    let imaj_durum_etiket = gtk::Label::new(None);
    imaj_durum_etiket.set_xalign(0.0);
    imaj_durum_etiket.set_ellipsize(pango::EllipsizeMode::End);
    imaj_durum_etiket.add_css_class("soluk-yazi");
    imaj_durum_etiket.set_visible(false);
    satir.append(&imaj_durum_etiket);

    let detay_akisi = gtk::FlowBox::new();
    detay_akisi.set_selection_mode(gtk::SelectionMode::None);
    detay_akisi.set_homogeneous(false);
    detay_akisi.set_column_spacing(16);
    detay_akisi.set_row_spacing(2);
    detay_akisi.set_min_children_per_line(1);
    detay_akisi.set_max_children_per_line(2);

    let bellek_etiket = gtk::Label::new(None);
    bellek_etiket.set_xalign(0.0);
    bellek_etiket.set_wrap(true);
    bellek_etiket.add_css_class("sayisal");
    bellek_etiket.add_css_class("soluk-yazi");

    let disk_etiket = gtk::Label::new(None);
    disk_etiket.set_xalign(0.0);
    disk_etiket.set_wrap(true);
    disk_etiket.add_css_class("sayisal");
    disk_etiket.add_css_class("soluk-yazi");

    detay_akisi.insert(&bellek_etiket, -1);
    detay_akisi.insert(&disk_etiket, -1);
    satir.append(&detay_akisi);

    let oran_deger = Rc::new(Cell::new(0.0_f64));
    let durum_deger = Rc::new(Cell::new(Durum::Normal));
    let cubuk = gtk::DrawingArea::new();
    cubuk.set_content_height(6);
    cubuk.set_hexpand(true);
    cubuk.set_visible(false);
    {
        let o = oran_deger.clone();
        let d = durum_deger.clone();
        let koyu = baglam.koyu.clone();
        let palet_sec = baglam.palet.clone();
        cubuk.set_draw_func(move |_alan, cr, w, h| {
            let p = RenkPaleti::al(palet_sec.get(), koyu.get());
            let renk = match d.get() {
                Durum::Normal => p.bellek,
                Durum::Uyari => p.uyari,
                Durum::Kritik => p.kritik,
            };
            bolumlu_cubuk_ciz(cr, w, h, &[(o.get(), renk)], p.cubuk_arka);
        });
    }
    satir.append(&cubuk);

    (
        satir,
        SatirBileseni {
            ad_etiket,
            motor_etiket,
            cpu_etiket,
            imaj_durum_etiket,
            bellek_etiket,
            disk_etiket,
            cubuk,
            oran: oran_deger,
            durum: durum_deger,
        },
    )
}

fn satir_guncelle(b: &SatirBileseni, v: &KonteynerSatirVeri, dil: Dil, m: &'static Metin) {
    let gorunen_ad = v.ad.as_deref().unwrap_or(&v.kisa_kimlik);
    b.ad_etiket.set_text(gorunen_ad);

    let motor_ad = match v.motor {
        Motor::Docker => m.konteyner_motor_docker,
        Motor::Podman => m.konteyner_motor_podman,
    };
    b.motor_etiket.set_text(motor_ad);

    match v.cpu_yuzde {
        Some(c) => b.cpu_etiket.set_text(&yuzde_ondalik(c, dil)),
        None => b.cpu_etiket.set_text("—"),
    }

    match (&v.imaj, &v.durum) {
        (Some(imaj), Some(durum)) => {
            b.imaj_durum_etiket
                .set_text(&format!("{imaj} · {}", soket_durum_metni(durum, m)));
            b.imaj_durum_etiket.set_visible(true);
        }
        (Some(imaj), None) => {
            b.imaj_durum_etiket.set_text(imaj);
            b.imaj_durum_etiket.set_visible(true);
        }
        (None, Some(durum)) => {
            b.imaj_durum_etiket.set_text(&soket_durum_metni(durum, m));
            b.imaj_durum_etiket.set_visible(true);
        }
        (None, None) => b.imaj_durum_etiket.set_visible(false),
    }

    match (v.bellek, v.bellek_siniri) {
        (Some(kull), Some(sinir)) if sinir > 0 => {
            let yazi = format!("{}: {} / {}", m.islem_sutun_ram, bayt(kull, dil), bayt(sinir, dil));
            b.bellek_etiket.set_text(&yazi);
            let r = oran(kull, sinir);
            b.oran.set(r);
            b.durum
                .set(Durum::esikten(r * 100.0, RAM_UYARI_YUZDE, RAM_KRITIK_YUZDE));
            b.cubuk.set_visible(true);
            b.cubuk.queue_draw();
        }
        (Some(kull), _) => {
            b.bellek_etiket
                .set_text(&format!("{}: {}", m.islem_sutun_ram, bayt(kull, dil)));
            b.cubuk.set_visible(false);
        }
        (None, _) => {
            b.bellek_etiket
                .set_text(&format!("{}: —", m.islem_sutun_ram));
            b.cubuk.set_visible(false);
        }
    }

    if v.okuma_bayt_sn.is_some() || v.yazma_bayt_sn.is_some() {
        let okuma = v
            .okuma_bayt_sn
            .map(|x| hiz(x, dil))
            .unwrap_or_else(|| "—".to_owned());
        let yazma = v
            .yazma_bayt_sn
            .map(|x| hiz(x, dil))
            .unwrap_or_else(|| "—".to_owned());
        b.disk_etiket.set_text(&doldur(
            m.gecmis_an_okuma_yazma,
            &[("okuma", &okuma), ("yazma", &yazma)],
        ));
        flow_oge_gorunurlugu(&b.disk_etiket, true);
    } else {
        flow_oge_gorunurlugu(&b.disk_etiket, false);
    }
}

fn kenar_ozeti_olustur(adet: usize, cpu: Option<f32>, dil: Dil, m: &'static Metin) -> KenarOzet {
    let metin_s = if adet == 0 {
        m.konteyner_kenar_yok.to_owned()
    } else {
        let adet_s = adet.to_string();
        match cpu {
            Some(c) => {
                let cpu_s = yuzde_tam(c, dil);
                if adet == 1 {
                    doldur(m.konteyner_kenar_ozet_tekil_cpu, &[("cpu", &cpu_s)])
                } else {
                    doldur(
                        m.konteyner_kenar_ozet_cpu,
                        &[("adet", &adet_s), ("cpu", &cpu_s)],
                    )
                }
            }
            None => {
                if adet == 1 {
                    m.konteyner_kenar_ozet_tekil.to_owned()
                } else {
                    doldur(m.konteyner_kenar_ozet_cogul, &[("adet", &adet_s)])
                }
            }
        }
    };
    KenarOzet {
        metin: metin_s,
        durum: None,
    }
}

fn soket_hatasi_metni(hata: SoketHatasi, m: &'static Metin) -> String {
    match hata {
        SoketHatasi::Yok => m.konteyner_hata_yok.to_owned(),
        SoketHatasi::IzinYok => m.konteyner_hata_izin.to_owned(),
        SoketHatasi::SureDoldu => m.konteyner_hata_sure.to_owned(),
        SoketHatasi::CokBuyuk => m.konteyner_hata_cok_buyuk.to_owned(),
        SoketHatasi::HttpDurumu(kod) => doldur(m.konteyner_hata_http, &[("kod", &kod.to_string())]),
        SoketHatasi::Bozuk => m.konteyner_hata_bozuk.to_owned(),
    }
}

fn soket_durum_metni(durum: &SoketDurumu, m: &'static Metin) -> String {
    match durum {
        SoketDurumu::Olusturuldu => m.konteyner_durum_olusturuldu.to_owned(),
        SoketDurumu::Calisiyor => m.konteyner_durum_calisiyor.to_owned(),
        SoketDurumu::Duraklatildi => m.konteyner_durum_duraklatildi.to_owned(),
        SoketDurumu::YenidenBasliyor => m.konteyner_durum_yeniden.to_owned(),
        SoketDurumu::Kaldiriliyor => m.konteyner_durum_kaldiriliyor.to_owned(),
        SoketDurumu::Durdu => m.konteyner_durum_durdu.to_owned(),
        SoketDurumu::Olu => m.konteyner_durum_olu.to_owned(),
        SoketDurumu::Diger(s) => s.clone(),
    }
}
