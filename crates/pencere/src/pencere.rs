//! Ana pencere kurulumu, sayfa yaşam döngüsü ve olay döngüsü.
//!
//! Pencere tekil sayfaları tanımaz; tüm sayfalar `sayfalar::sayfalari_kur`
//! kayıt listesinden `Box<dyn Sayfa>` olarak yönetilir.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use adw::prelude::*;
use gtk::{gdk, glib};

use ortak::ayar::Ayar;
use ortak::metin::{doldur, metin, Dil, DilSecimi};
use ortak::olcum::TamSatir;

use crate::ayarlar::{AyarlarBaglami, AyarlarYoneticisi};
use crate::gecmis::Gecmis;
use crate::gorunum::{self, GorunumModeli};
use crate::kenar::KenarCubugu;
use crate::rapor::RaporYoneticisi;
use crate::sayfalar::{sayfalari_kur, CizimBaglami, Sayfa, SayfaBaglami};
use crate::teshis_durum::TeshisTamponu;
use crate::veri::{self, DemoKipi, VeriOlayi};

const STIL_CSS: &str = include_str!("stil.css");

struct PencereDurumu {
    ayar: Ayar,
    sayfalar: Vec<Box<dyn Sayfa>>,
    aktif_indeks: usize,
    son_satir: Option<TamSatir>,
    bagli: bool,
    yigin: gtk::Stack,
    icerik_baslik: adw::WindowTitle,
    bilgi_seridi: gtk::Box,
    bilgi_metni: gtk::Label,
    kenar: KenarCubugu,
    gecmis: Rc<RefCell<Gecmis>>,
    teshis_tamponu: Rc<RefCell<TeshisTamponu>>,
}

impl PencereDurumu {
    /// Gelen ajan satırını geçmişe ve teşhis tamponuna kaydeder (arayüzü çizmeden).
    fn tampona_kaydet(&mut self, satir: TamSatir) -> TamSatir {
        if let Ok(mut g) = self.gecmis.try_borrow_mut() {
            g.kaydet_tam_satir(&satir, self.ayar.gpu_secimi);
        }
        if let Ok(mut t) = self.teshis_tamponu.try_borrow_mut() {
            t.ekle(satir.satir.ajan.clone());
        }
        satir
    }

    fn olcum_yansit(&mut self, satir: TamSatir) {
        self.bagli = true;
        self.bilgi_seridi.set_visible(false);

        // Kullanılabilirlik ve kenar özetleri
        for sayfa in &self.sayfalar {
            let kullanilabilir = sayfa.kullanilabilir_tam_satirdan(Some(&satir));
            self.kenar.gorunurluk_ayarla(sayfa.kimlik(), kullanilabilir);
            if let Some(ozet) = sayfa.kenar_ozeti_tam_satirdan(&satir, &self.ayar) {
                self.kenar.ozet_guncelle(sayfa.kimlik(), &ozet);
            }
        }
        self.kenar.grafikleri_ciz();

        // Aktif sayfa artık kullanılamıyorsa ilk kullanılabilir sayfaya geç
        let aktif_uygun = self
            .sayfalar
            .get(self.aktif_indeks)
            .is_some_and(|s| s.kullanilabilir_tam_satirdan(Some(&satir)));
        if !aktif_uygun {
            if let Some(yeni_idx) = self.ilk_kullanilabilir_indeks(Some(&satir)) {
                self.indekse_gec(yeni_idx, Some(&satir));
            }
        } else if let Some(aktif) = self.sayfalar.get_mut(self.aktif_indeks) {
            aktif.guncelle_tam_satirdan(&satir, &self.ayar);
        }

        self.son_satir = Some(satir);
    }

    fn baglanti_durumu(&mut self, mesaj: &str, temizle_gerekli: bool) {
        self.bagli = false;
        self.bilgi_metni.set_text(mesaj);
        self.bilgi_seridi.set_visible(true);

        if temizle_gerekli {
            self.son_satir = None;
            if let Ok(mut g) = self.gecmis.try_borrow_mut() {
                g.temizle();
            }
            if let Ok(mut t) = self.teshis_tamponu.try_borrow_mut() {
                t.temizle();
            }
            self.kenar.olcum_ozetlerini_temizle();
            for sayfa in &mut self.sayfalar {
                sayfa.temizle();
            }
        }
    }

    fn kimlikle_sec(&mut self, kimlik: &str) {
        let Some(indeks) = self.sayfalar.iter().position(|s| s.kimlik() == kimlik) else {
            return;
        };
        if !self.sayfalar[indeks].kullanilabilir_tam_satirdan(self.son_satir.as_ref()) {
            return;
        }
        let alinan = self.son_satir.take();
        self.indekse_gec(indeks, alinan.as_ref());
        self.son_satir = alinan;
    }

    fn indekse_gec(&mut self, yeni_indeks: usize, satir: Option<&TamSatir>) {
        if yeni_indeks >= self.sayfalar.len() {
            return;
        }
        if self.aktif_indeks != yeni_indeks {
            let eski_bilgi = if let Some(eski) = self.sayfalar.get_mut(self.aktif_indeks) {
                eski.gizle();
                Some((eski.kimlik(), eski.kullanilabilir_tam_satirdan(satir)))
            } else {
                None
            };
            if let Some((eski_kimlik, eski_gorunur)) = eski_bilgi {
                self.kenar.gorunurluk_ayarla(eski_kimlik, eski_gorunur);
            }
            self.aktif_indeks = yeni_indeks;
        }

        let (kimlik, baslik, yeni_gorunur) = {
            let aktif = &mut self.sayfalar[self.aktif_indeks];
            aktif.goster();
            if let Some(s) = satir {
                aktif.guncelle_tam_satirdan(s, &self.ayar);
            } else {
                aktif.ciz();
            }
            (
                aktif.kimlik(),
                aktif.baslik(),
                aktif.kullanilabilir_tam_satirdan(satir),
            )
        };

        self.kenar.gorunurluk_ayarla(kimlik, yeni_gorunur);
        self.yigin.set_visible_child_name(kimlik);
        self.icerik_baslik.set_title(baslik);
        self.kenar.secili_goster(kimlik);
    }

    fn ilk_kullanilabilir_indeks(&self, satir: Option<&TamSatir>) -> Option<usize> {
        self.sayfalar
            .iter()
            .position(|s| s.kullanilabilir_tam_satirdan(satir))
    }

    fn periyodik_sayfalari_isle(&mut self) {
        let son_satir = self.son_satir.as_ref();
        for sayfa in &mut self.sayfalar {
            let kimlik = sayfa.kimlik();
            if let Some(ozet) = sayfa.periyodik_isle() {
                self.kenar.ozet_guncelle(kimlik, &ozet);
            }
            self.kenar
                .gorunurluk_ayarla(kimlik, sayfa.kullanilabilir_tam_satirdan(son_satir));
        }
    }

    fn tema_yenile(&self) {
        self.kenar.grafikleri_ciz();
        if let Some(aktif) = self.sayfalar.get(self.aktif_indeks) {
            aktif.ciz();
        }
    }

    fn ayar_yenile(&mut self, yeni: Ayar) {
        self.ayar = yeni;
        if let Ok(mut g) = self.gecmis.try_borrow_mut() {
            g.secili_gpu_guncelle(self.ayar.gpu_secimi);
        }
        if let Some(satir) = self.son_satir.take() {
            for sayfa in &self.sayfalar {
                if let Some(ozet) = sayfa.kenar_ozeti_tam_satirdan(&satir, &self.ayar) {
                    self.kenar.ozet_guncelle(sayfa.kimlik(), &ozet);
                }
            }
            if let Some(aktif) = self.sayfalar.get_mut(self.aktif_indeks) {
                aktif.guncelle_tam_satirdan(&satir, &self.ayar);
            }
            self.son_satir = Some(satir);
        }
        self.tema_yenile();
    }

    fn kapat(&mut self) {
        for sayfa in &mut self.sayfalar {
            sayfa.kapat();
        }
    }
}

pub fn css_yukle() {
    let saglayici = gtk::CssProvider::new();
    saglayici.load_from_data(STIL_CSS);
    if let Some(ekran) = gdk::Display::default() {
        gtk::style_context_add_provider_for_display(
            &ekran,
            &saglayici,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
}

pub fn kur(
    app: &adw::Application,
    demo: DemoKipi,
    dil_secimi: DilSecimi,
    dil: Dil,
    baslangic_sayfasi: Option<&str>,
    ayarlar_acik: bool,
) {
    let demo_etkin = demo.etkin();
    let m = metin(dil);
    let ayar = Ayar::yukle();
    let baslangic_gorunum = gorunum::yukle();
    gorunum::tema_uygula(baslangic_gorunum.tema);

    let gecmis = Rc::new(RefCell::new(Gecmis::ayardan(&ayar)));
    let teshis_tamponu = Rc::new(RefCell::new(TeshisTamponu::ayardan(&ayar)));
    let stil_yoneticisi = adw::StyleManager::default();
    let koyu = Rc::new(Cell::new(stil_yoneticisi.is_dark()));
    let palet = Rc::new(Cell::new(baslangic_gorunum.palet));

    let cizim = CizimBaglami {
        gecmis: gecmis.clone(),
        koyu: koyu.clone(),
        palet: palet.clone(),
        dil,
    };

    let pencere = adw::ApplicationWindow::builder()
        .application(app)
        .title(m.uygulama_adi)
        .default_width(1060)
        .default_height(720)
        .width_request(360)
        .height_request(420)
        .build();

    if koyu.get() {
        pencere.add_css_class("koyu");
    }

    let toast_katmani = adw::ToastOverlay::new();
    let bildir: Rc<dyn Fn(&str)> = {
        let katman = toast_katmani.clone();
        Rc::new(move |metin: &str| {
            // libadwaita 1.1'de AdwToast başlığı Pango markup olarak yorumlanır.
            let guvenli = glib::markup_escape_text(metin);
            let bildirim = adw::Toast::new(&guvenli);
            bildirim.set_timeout(4);
            katman.add_toast(bildirim);
        })
    };

    // Sayfa içi yönlendirme geri çağrısı: RefCell çift ödünç almayı önlemek için
    // sonraki ana döngü adımına ertelenir.
    let yonlendirme_hedefi: Rc<RefCell<Option<(Rc<RefCell<PencereDurumu>>, adw::Leaflet)>>> =
        Rc::new(RefCell::new(None));
    let git: Rc<dyn Fn(&str)> = {
        let hedef_ref = yonlendirme_hedefi.clone();
        Rc::new(move |kimlik: &str| {
            let kimlik_s = kimlik.to_owned();
            let h = hedef_ref.clone();
            glib::idle_add_local_once(move || {
                let cift = h.try_borrow().ok().and_then(|o| o.clone());
                if let Some((durum_rc, lf)) = cift {
                    if let Ok(mut d) = durum_rc.try_borrow_mut() {
                        d.kimlikle_sec(&kimlik_s);
                    }
                    if lf.is_folded() {
                        lf.navigate(adw::NavigationDirection::Forward);
                    }
                }
            });
        })
    };

    // Tek kayıt listesinden bütün sayfaları kur
    let sayfa_baglami = SayfaBaglami {
        pencere: &pencere,
        cizim,
        teshis_tamponu: teshis_tamponu.clone(),
        ayar: &ayar,
        dil,
        demo: demo_etkin,
        demo_kipi: demo,
        bildir: bildir.clone(),
        git,
    };
    let sayfalar = sayfalari_kur(&sayfa_baglami);

    // Ana katlanabilir düzen (GTK 4.6 + libadwaita 1.1: adw::Leaflet)
    let leaflet = adw::Leaflet::builder()
        .can_unfold(true)
        .can_navigate_back(true)
        .build();

    // --- Sol kenar çubuğu ---
    let kenar_kutu = gtk::Box::new(gtk::Orientation::Vertical, 0);
    kenar_kutu.set_width_request(235);
    kenar_kutu.set_hexpand(false);

    let kenar_ust_bar = adw::HeaderBar::new();
    kenar_ust_bar.set_show_end_title_buttons(false);
    let kenar_baslik = adw::WindowTitle::new(m.uygulama_adi, "");
    kenar_ust_bar.set_title_widget(Some(&kenar_baslik));
    kenar_kutu.append(&kenar_ust_bar);

    let kenar = KenarCubugu::yeni(&sayfalar, m);
    let kenar_kaydirma = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vexpand(true)
        .child(&kenar.liste)
        .build();
    kenar_kutu.append(&kenar_kaydirma);

    // --- Sağ içerik alanı ---
    let icerik_kutu = gtk::Box::new(gtk::Orientation::Vertical, 0);
    icerik_kutu.set_hexpand(true);

    let icerik_ust_bar = adw::HeaderBar::new();
    icerik_ust_bar.set_show_start_title_buttons(false);

    let geri_dugme = gtk::Button::from_icon_name("go-previous-symbolic");
    geri_dugme.set_tooltip_text(Some(m.geri_ipucu));
    geri_dugme.set_visible(false);
    icerik_ust_bar.pack_start(&geri_dugme);

    let baslangic_indeks = baslangic_sayfasi
        .and_then(|k| {
            sayfalar
                .iter()
                .position(|s| s.kimlik() == k && s.baslangicta_acilabilir())
        })
        .unwrap_or(0);

    let ilk_baslik = sayfalar
        .get(baslangic_indeks)
        .map(|s| s.baslik())
        .unwrap_or(m.uygulama_adi);
    let icerik_baslik = adw::WindowTitle::new(ilk_baslik, "");
    icerik_ust_bar.set_title_widget(Some(&icerik_baslik));

    // Bağlantı durum bilgi şeridi
    let bilgi_seridi = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    bilgi_seridi.add_css_class("bilgi-seridi");
    bilgi_seridi.set_visible(!demo_etkin);
    let bilgi_metni = gtk::Label::new(None);
    bilgi_metni.set_text(m.ajana_baglaniliyor);
    bilgi_metni.set_xalign(0.0);
    bilgi_metni.set_hexpand(true);
    bilgi_seridi.append(&bilgi_metni);

    // Sayfalar yığını (hhomogeneous=false: geniş bir sayfa dar pencerede diğerlerini kesmez)
    let yigin = gtk::Stack::new();
    yigin.set_hhomogeneous(false);
    yigin.set_transition_type(gtk::StackTransitionType::Crossfade);
    yigin.set_transition_duration(150);
    yigin.set_vexpand(true);
    yigin.set_hexpand(true);
    for sayfa in &sayfalar {
        yigin.add_named(&sayfa.kok(), Some(sayfa.kimlik()));
    }

    let durum = Rc::new(RefCell::new(PencereDurumu {
        ayar: ayar.clone(),
        sayfalar,
        aktif_indeks: baslangic_indeks,
        son_satir: None,
        bagli: false,
        yigin: yigin.clone(),
        icerik_baslik,
        bilgi_seridi: bilgi_seridi.clone(),
        bilgi_metni,
        kenar,
        gecmis,
        teshis_tamponu,
    }));

    *yonlendirme_hedefi.borrow_mut() = Some((durum.clone(), leaflet.clone()));

    // Başlangıç sayfasını etkinleştir
    durum.borrow_mut().indekse_gec(baslangic_indeks, None);

    // Başlık çubuğu sağ taraf: Görünüm menüsü ve (varsa) Demo rozeti
    let gorunum_degisti: Rc<dyn Fn(ortak::gorunum::Gorunum)> = {
        let p = palet.clone();
        let d = durum.clone();
        Rc::new(move |yeni| {
            p.set(yeni.palet);
            if let Ok(st) = d.try_borrow() {
                st.tema_yenile();
            }
        })
    };
    let gorunum_modeli = GorunumModeli::yeni(
        baslangic_gorunum,
        dil_secimi,
        m,
        gorunum_degisti,
        bildir.clone(),
    );

    let rapor_yoneticisi = Rc::new(RaporYoneticisi::yeni());
    let rapor_ac: Rc<dyn Fn()> = {
        let yon = rapor_yoneticisi.clone();
        let p_zayif = pencere.downgrade();
        let d = durum.clone();
        Rc::new(move || {
            let Some(p) = p_zayif.upgrade() else {
                return;
            };
            let son_olcum = d
                .try_borrow()
                .ok()
                .and_then(|st| st.teshis_tamponu.try_borrow().ok().and_then(|t| t.son_olcum()));
            yon.ac_veya_one_getir(&p, dil, demo_etkin, son_olcum);
        })
    };

    let mini_ac: Rc<dyn Fn()> = {
        let bildir_k = bildir.clone();
        Rc::new(move || {
            if let Err(e) = crate::mini::surec_ac(true, demo, false) {
                bildir_k(&doldur(m.mini_acilamadi, &[("hata", &e.to_string())]));
            }
        })
    };

    let ayarlar_yoneticisi = Rc::new(AyarlarYoneticisi::yeni(demo_etkin));
    let ayarlar_ac: Rc<dyn Fn()> = {
        let yon = ayarlar_yoneticisi.clone();
        let p_zayif = pencere.downgrade();
        let d = durum.clone();
        let gm = gorunum_modeli.clone();
        let mini_k = mini_ac.clone();
        let bildir_k = bildir.clone();
        Rc::new(move || {
            let Some(p) = p_zayif.upgrade() else {
                return;
            };
            let gpu_sayisi = d
                .try_borrow()
                .ok()
                .and_then(|st| st.son_satir.as_ref().map(|s| s.satir.ajan.olcum.gpular.len()))
                .unwrap_or(if demo_etkin { 2 } else { 0 });
            let d_yenile = d.clone();
            let ayar_degisti: Rc<dyn Fn()> = Rc::new(move || {
                let yeni = Ayar::yukle();
                if let Ok(mut st) = d_yenile.try_borrow_mut() {
                    st.ayar_yenile(yeni);
                }
            });
            yon.ac_veya_one_getir(AyarlarBaglami {
                ana_pencere: p,
                dil,
                gorunum_modeli: gm.clone(),
                gpu_sayisi,
                mini_ac: mini_k.clone(),
                ayar_degisti,
                ana_bildir: bildir_k.clone(),
            });
        })
    };

    let gorunum_dugme = gorunum::menu_dugmesi_kur(
        gorunum_modeli,
        dil,
        koyu.clone(),
        ayarlar_ac.clone(),
        rapor_ac,
        mini_ac,
    );
    icerik_ust_bar.pack_end(&gorunum_dugme);

    // Ctrl+, kısayolu Ayarlar penceresini açar.
    let kisayol_denetleyici = gtk::EventControllerKey::new();
    {
        let ac = ayarlar_ac.clone();
        kisayol_denetleyici.connect_key_pressed(move |_, tus, _, durum_mask| {
            if tus == gdk::Key::comma
                && durum_mask.contains(gdk::ModifierType::CONTROL_MASK)
                && !durum_mask.intersects(
                    gdk::ModifierType::ALT_MASK | gdk::ModifierType::SUPER_MASK,
                )
            {
                ac();
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        });
    }
    pencere.add_controller(kisayol_denetleyici);

    if demo_etkin {
        let demo_rozet = gtk::Label::new(None);
        demo_rozet.set_text(m.demo_rozet);
        demo_rozet.add_css_class("demo-rozet");
        demo_rozet.set_valign(gtk::Align::Center);
        icerik_ust_bar.pack_end(&demo_rozet);
    }

    icerik_kutu.append(&icerik_ust_bar);
    icerik_kutu.append(&bilgi_seridi);
    icerik_kutu.append(&yigin);

    // Leaflet + ToastOverlay montajı
    leaflet.append(&kenar_kutu);
    let ayirici = gtk::Separator::new(gtk::Orientation::Vertical);
    let ayirici_sayfa = leaflet.append(&ayirici);
    ayirici_sayfa.set_navigatable(false);
    leaflet.append(&icerik_kutu);
    leaflet.set_visible_child(&icerik_kutu);

    toast_katmani.set_child(Some(&leaflet));
    pencere.set_content(Some(&toast_katmani));

    // Dar pencerede katlanma ve geri düğmesi
    {
        let geri = geri_dugme.clone();
        let k_bar = kenar_ust_bar.clone();
        let i_bar = icerik_ust_bar.clone();
        leaflet.connect_folded_notify(move |lf| {
            let katli = lf.is_folded();
            geri.set_visible(katli);
            k_bar.set_show_end_title_buttons(katli);
            i_bar.set_show_start_title_buttons(katli);
        });
    }
    {
        let lf = leaflet.clone();
        geri_dugme.connect_clicked(move |_| {
            lf.navigate(adw::NavigationDirection::Back);
        });
    }

    // Kenar çubuğu satır seçimi (sayfa kimliğine bağlı)
    {
        let d = durum.clone();
        let lf = leaflet.clone();
        durum.borrow().kenar.secim_bagla(move |kimlik| {
            if let Ok(mut st) = d.try_borrow_mut() {
                st.kimlikle_sec(kimlik);
            }
            if lf.is_folded() {
                lf.navigate(adw::NavigationDirection::Forward);
            }
        });
    }

    // Tema (açık / koyu) değişimi
    {
        let p = pencere.clone();
        let k = koyu.clone();
        let d = durum.clone();
        stil_yoneticisi.connect_dark_notify(move |sm| {
            let yeni_koyu = sm.is_dark();
            k.set(yeni_koyu);
            if yeni_koyu {
                p.add_css_class("koyu");
            } else {
                p.remove_css_class("koyu");
            }
            if let Ok(st) = d.try_borrow() {
                st.tema_yenile();
            }
        });
    }

    // Arka plan ajan okuyucusu ve ana döngü zamanlayıcısı
    let durdur = Arc::new(AtomicBool::new(false));
    let rx = veri::baslat(demo, dil, ayar.yenileme_ms, durdur.clone());

    {
        let durdur_kapat = durdur.clone();
        let d = durum.clone();
        let ay = ayarlar_yoneticisi.clone();
        pencere.connect_close_request(move |_| {
            durdur_kapat.store(true, Ordering::Relaxed);
            ay.kapat_ve_bekle();
            if let Ok(mut st) = d.try_borrow_mut() {
                st.kapat();
            }
            glib::Propagation::Proceed
        });
    }

    {
        let d = durum.clone();
        let durdur_dongu = durdur.clone();
        let ay = ayarlar_yoneticisi;
        glib::timeout_add_local(Duration::from_millis(100), move || {
            if durdur_dongu.load(Ordering::Relaxed) {
                return glib::ControlFlow::Break;
            }

            ay.arka_plan_isle();

            let Ok(mut durum_mut) = d.try_borrow_mut() else {
                return glib::ControlFlow::Continue;
            };
            let mut son_satir: Option<TamSatir> = None;
            let mut son_baglanti_olayi: Option<VeriOlayi> = None;

            loop {
                match rx.try_recv() {
                    Ok(VeriOlayi::TopluOlcum(yigin)) => {
                        for o in yigin {
                            son_satir = Some(durum_mut.tampona_kaydet(o));
                        }
                        son_baglanti_olayi = None;
                    }
                    Ok(VeriOlayi::Olcum(o)) => {
                        son_satir = Some(durum_mut.tampona_kaydet(o));
                        son_baglanti_olayi = None;
                    }
                    Ok(VeriOlayi::Baglaniliyor) => {
                        son_satir = None;
                        son_baglanti_olayi = Some(VeriOlayi::Baglaniliyor);
                    }
                    Ok(VeriOlayi::Koptu) => {
                        son_satir = None;
                        son_baglanti_olayi = Some(VeriOlayi::Koptu);
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => break,
                }
            }

            if let Some(satir) = son_satir {
                let gpu_sayisi = satir.satir.ajan.olcum.gpular.len();
                durum_mut.olcum_yansit(satir);
                ay.gpu_durumunu_guncelle(gpu_sayisi);
            } else if let Some(olay) = son_baglanti_olayi {
                match olay {
                    VeriOlayi::Baglaniliyor => {
                        let temizle = durum_mut.bagli;
                        durum_mut.baglanti_durumu(m.ajana_baglaniliyor, temizle);
                    }
                    VeriOlayi::Koptu => {
                        durum_mut.baglanti_durumu(m.ajan_baglantisi_kesildi, true);
                    }
                    VeriOlayi::TopluOlcum(_) | VeriOlayi::Olcum(_) => {}
                }
            }

            durum_mut.periyodik_sayfalari_isle();
            glib::ControlFlow::Continue
        });
    }

    pencere.present();
    if ayarlar_acik {
        let ac = ayarlar_ac;
        glib::idle_add_local_once(move || ac());
    }
}
