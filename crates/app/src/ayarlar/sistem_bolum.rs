//! Ayarlar penceresinin `ayar.yaml` tabanlı bölümleri:
//! Üst bar, Kara kutu, Bildirimler, ROS kaydı ve Yüzen gösterge.
//!
//! Bellek sızıntısını önlemek için sinyal kapanışlarının hiçbiri pencere ya da
//! kardeş bileşenlere güçlü başvuru tutmaz (`downgrade()` / `Rc::downgrade`).

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use adw::prelude::*;
use gtk::glib;

use ortak::ayar::{Ayar, EN_COK_ROS_TOPIC};
use ortak::metin::{doldur, Dil, Metin};

use crate::ayar_yaz::Deger;
use crate::ayarlar::mantik::{
    bildirim_ozet_cumlesi, esik_it_kritik, esik_it_uyari, gpu_secimi_anahtari,
    gpu_secimi_gorunur_mu, gpu_secimi_indeksi, ros_domain_coz, topic_ekle_denetle, SayiSinirlari,
};

pub type AnlikYazFn = Rc<dyn Fn(&'static str, &'static str, Deger)>;
pub type GecikmeliYazFn = Rc<dyn Fn(&'static str, &'static str, Deger)>;
pub type GecikmeliIptalFn = Rc<dyn Fn(&'static str, &'static str)>;

/// `AyarKontrolleri::kur` için başlangıç bağımlılıkları.
pub struct KontrolKurBaglami<'a> {
    pub baslangic: &'a Ayar,
    pub gpu_sayisi: usize,
    pub demo: bool,
    pub ros_goster: bool,
    pub silme_suruyor: bool,
    pub dil: Dil,
    pub m: &'static Metin,
    pub anlik_yaz: AnlikYazFn,
    pub gecikmeli_yaz: GecikmeliYazFn,
    pub gecikmeli_iptal: GecikmeliIptalFn,
    pub kaydi_sil: Rc<dyn Fn()>,
    pub mini_ac: Rc<dyn Fn()>,
}

/// Sayfa kaydırılırken SpinButton değerinin tekerlekle istemeden değişmesini önler.
pub fn tekerlegi_kapat(spin: &gtk::SpinButton) {
    let denetleyiciler = spin.observe_controllers();
    for i in 0..denetleyiciler.n_items() {
        if let Some(nesne) = denetleyiciler.item(i) {
            if let Ok(kaydir) = nesne.downcast::<gtk::EventControllerScroll>() {
                kaydir.set_propagation_phase(gtk::PropagationPhase::None);
            }
        }
    }
}

fn spin_olustur(deger: u64, adim: f64) -> gtk::SpinButton {
    let ayarlama = gtk::Adjustment::new(deger as f64, 0.0, 100_000.0, adim, adim * 5.0, 0.0);
    let spin = gtk::SpinButton::new(Some(&ayarlama), adim, 0);
    spin.set_numeric(true);
    spin.set_valign(gtk::Align::Center);
    spin.set_width_chars(6);
    spin.set_sensitive(false);
    tekerlegi_kapat(&spin);
    spin
}

fn spin_sinirla(spin: &gtk::SpinButton, aralik: (u64, u64), deger: u64, etkin: bool) {
    let adj = spin.adjustment();
    adj.set_lower(aralik.0 as f64);
    adj.set_upper(aralik.1 as f64);
    let kirpilmis = deger.clamp(aralik.0, aralik.1);
    spin.set_value(kirpilmis as f64);
    spin.set_sensitive(etkin);
}

fn spin_satiri_ekle(
    grup: &adw::PreferencesGroup,
    baslik: &str,
    alt_baslik: Option<&str>,
    spin: &gtk::SpinButton,
) -> adw::ActionRow {
    let mut kurucu = adw::ActionRow::builder().title(glib::markup_escape_text(baslik));
    if let Some(alt) = alt_baslik {
        kurucu = kurucu.subtitle(glib::markup_escape_text(alt));
    }
    let satir = kurucu.build();
    satir.add_suffix(spin);
    satir.set_activatable_widget(Some(spin));
    grup.add(&satir);
    satir
}

/// Topic satırlarını yeniden kurmak için yalnızca zayıf GObject/Rc başvuruları tutar;
/// böylece ekle/kaldır kapanışları döngü oluşturmaz ve eski satırlar anında bırakılır.
#[derive(Clone)]
struct TopicListeZayif {
    grup: glib::WeakRef<adw::PreferencesGroup>,
    topicler: Weak<RefCell<Vec<String>>>,
    satirlar: Weak<RefCell<Vec<adw::ActionRow>>>,
    topic_hata: glib::WeakRef<gtk::Label>,
    topic_girdi: glib::WeakRef<gtk::Entry>,
    topic_ekle_dugme: glib::WeakRef<gtk::Button>,
    anlik_yaz: AnlikYazFn,
    m: &'static Metin,
}

impl TopicListeZayif {
    fn yeniden_ciz(&self) {
        let (Some(grup), Some(topicler_rc), Some(satirlar_rc)) = (
            self.grup.upgrade(),
            self.topicler.upgrade(),
            self.satirlar.upgrade(),
        ) else {
            return;
        };

        {
            let mut eski_satirlar = satirlar_rc.borrow_mut();
            for eski in eski_satirlar.drain(..) {
                grup.remove(&eski);
            }
        }

        let mevcut: Vec<String> = topicler_rc.borrow().clone();
        let mut yeni_satirlar = Vec::with_capacity(mevcut.len());
        for topic in &mevcut {
            let satir = adw::ActionRow::builder()
                .title(glib::markup_escape_text(topic))
                .build();
            let kaldir_etiket = doldur(self.m.ayarlar_ros_topic_kaldir_ipucu, &[("topic", topic)]);
            let kaldir = gtk::Button::from_icon_name("user-trash-symbolic");
            kaldir.add_css_class("flat");
            kaldir.set_valign(gtk::Align::Center);
            kaldir.set_tooltip_text(Some(&kaldir_etiket));
            kaldir.update_property(&[gtk::accessible::Property::Label(&kaldir_etiket)]);

            let topic_ad = topic.clone();
            let gorunum = self.clone();
            kaldir.connect_clicked(move |_| {
                let Some(t_rc) = gorunum.topicler.upgrade() else {
                    return;
                };
                let yeni: Vec<String> = {
                    let mut liste = t_rc.borrow_mut();
                    liste.retain(|t| t != &topic_ad);
                    liste.clone()
                };
                if let Some(hata) = gorunum.topic_hata.upgrade() {
                    hata.set_visible(false);
                }
                gorunum.yeniden_ciz();
                (gorunum.anlik_yaz)("kara_kutu", "ros_topicleri", Deger::Liste(yeni));
            });

            satir.add_suffix(&kaldir);
            grup.add(&satir);
            yeni_satirlar.push(satir);
        }
        *satirlar_rc.borrow_mut() = yeni_satirlar;

        let eklenebilir = mevcut.len() < EN_COK_ROS_TOPIC;
        if let Some(d) = self.topic_ekle_dugme.upgrade() {
            d.set_sensitive(eklenebilir);
        }
        if let Some(g) = self.topic_girdi.upgrade() {
            g.set_sensitive(eklenebilir);
        }
    }
}

struct RosDenetimleri {
    grup: adw::PreferencesGroup,
    kara_kutu_not: gtk::Label,
    ros_kaydi: gtk::Switch,
    domain_girdi: gtk::Entry,
    domain_hata: gtk::Label,
    domain_sinir: Rc<Cell<Option<(u64, u64)>>>,
    topicler: Rc<RefCell<Vec<String>>>,
    _topic_satirlari: Rc<RefCell<Vec<adw::ActionRow>>>,
    topic_gorunumu: TopicListeZayif,
}

impl RosDenetimleri {
    fn topicleri_yenile(&self, yeni_liste: &[String]) {
        {
            let mut mevcut = self.topicler.borrow_mut();
            mevcut.clear();
            mevcut.extend(yeni_liste.iter().cloned());
        }
        self.topic_gorunumu.yeniden_ciz();
    }

    fn domain_yansit(&self, id: Option<u32>) {
        let domain_metin = id.map(|n| n.to_string()).unwrap_or_default();
        if self.domain_girdi.text().as_str() != domain_metin {
            self.domain_girdi.set_text(&domain_metin);
        }
        self.domain_hata.set_visible(false);
    }
}

/// `ayar.yaml` üzerindeki tüm ayarları yöneten GTK/libadwaita denetim grubu.
pub struct AyarKontrolleri {
    pub ust_bar_grup: adw::PreferencesGroup,
    pub kara_kutu_grup: adw::PreferencesGroup,
    pub bildirim_grup: adw::PreferencesGroup,
    pub ros_grup: Option<adw::PreferencesGroup>,
    pub yuzen_grup: adw::PreferencesGroup,

    senkron: Rc<Cell<bool>>,
    demo: bool,
    gpu_goster: gtk::Switch,
    gpu_secimi_satir: adw::ComboRow,
    cpu_uyari: gtk::SpinButton,
    cpu_kritik: gtk::SpinButton,
    gpu_uyari_satir: adw::ActionRow,
    gpu_kritik_satir: adw::ActionRow,
    gpu_uyari: gtk::SpinButton,
    gpu_kritik: gtk::SpinButton,

    kara_kutu_acik: gtk::Switch,
    ayrinti_saat: gtk::SpinButton,
    ozet_gun: gtk::SpinButton,
    en_cok_mb: gtk::SpinButton,
    sil_dugme: gtk::Button,

    bildirim_acik: gtk::Switch,
    bildirim_satir: adw::ActionRow,
    bildirim_kara_kutu_not: gtk::Label,

    ros: Option<RosDenetimleri>,

    grafik_sn: gtk::SpinButton,
    yoklama_ms: gtk::SpinButton,
    fps_yenileme_ms: gtk::SpinButton,
    dil: Dil,
    m: &'static Metin,
}

impl AyarKontrolleri {
    pub fn kur(b: KontrolKurBaglami<'_>) -> Self {
        let KontrolKurBaglami {
            baslangic,
            gpu_sayisi,
            demo,
            ros_goster,
            silme_suruyor,
            dil,
            m,
            anlik_yaz,
            gecikmeli_yaz,
            gecikmeli_iptal,
            kaydi_sil,
            mini_ac,
        } = b;
        let gpu_var = gpu_sayisi >= 1;
        let senkron = Rc::new(Cell::new(false));

        // --- b) Üst bar ve sıcaklık eşikleri ---
        let ust_bar_grup = adw::PreferencesGroup::new();
        ust_bar_grup.set_title(m.ayarlar_grup_ust_bar);

        let gpu_goster = gtk::Switch::new();
        gpu_goster.set_valign(gtk::Align::Center);
        gpu_goster.set_active(baslangic.gpu_goster);
        let gpu_goster_satir = adw::ActionRow::builder()
            .title(glib::markup_escape_text(m.ayarlar_ust_bar_gpu_goster))
            .subtitle(glib::markup_escape_text(m.ayarlar_ust_bar_gpu_goster_alt))
            .build();
        gpu_goster_satir.add_suffix(&gpu_goster);
        gpu_goster_satir.set_activatable_widget(Some(&gpu_goster));
        ust_bar_grup.add(&gpu_goster_satir);

        let gpu_secimi_model = gtk::StringList::new(&[
            m.ayarlar_gpu_secimi_otomatik,
            m.ayarlar_gpu_secimi_nvidia,
            m.ayarlar_gpu_secimi_intel,
            m.ayarlar_gpu_secimi_amd,
        ]);
        let gpu_secimi_satir = adw::ComboRow::builder()
            .title(glib::markup_escape_text(m.ayarlar_ust_bar_gpu_secimi))
            .subtitle(glib::markup_escape_text(m.ayarlar_ust_bar_gpu_secimi_alt))
            .model(&gpu_secimi_model)
            .selected(gpu_secimi_indeksi(baslangic.gpu_secimi))
            .sensitive(baslangic.gpu_goster)
            .visible(gpu_secimi_gorunur_mu(gpu_sayisi, demo))
            .build();
        ust_bar_grup.add(&gpu_secimi_satir);

        {
            let senk = senkron.clone();
            let yaz = anlik_yaz.clone();
            let secim_zayif = gpu_secimi_satir.downgrade();
            gpu_goster.connect_state_set(move |_, acik| {
                if !senk.get() {
                    if let Some(s) = secim_zayif.upgrade() {
                        s.set_sensitive(acik);
                    }
                    yaz("ust_bar", "gpu_goster", Deger::Mantik(acik));
                }
                glib::Propagation::Proceed
            });
        }
        {
            let senk = senkron.clone();
            let yaz = anlik_yaz.clone();
            gpu_secimi_satir.connect_selected_notify(move |satir| {
                if senk.get() {
                    return;
                }
                if let Some(anahtar) = gpu_secimi_anahtari(satir.selected()) {
                    yaz("ust_bar", "gpu_secimi", Deger::Metin(anahtar.to_owned()));
                }
            });
        }

        let cpu_uyari = spin_olustur(baslangic.cpu_sicaklik_uyari_c, 1.0);
        let cpu_kritik = spin_olustur(baslangic.cpu_sicaklik_kritik_c, 1.0);
        spin_satiri_ekle(&ust_bar_grup, m.ayarlar_esik_cpu_uyari, None, &cpu_uyari);
        spin_satiri_ekle(&ust_bar_grup, m.ayarlar_esik_cpu_kritik, None, &cpu_kritik);
        esik_ciftini_bagla(
            &cpu_uyari,
            &cpu_kritik,
            "cpu_sicaklik_uyari_c",
            "cpu_sicaklik_kritik_c",
            &senkron,
            &gecikmeli_yaz,
        );

        let gpu_uyari = spin_olustur(baslangic.gpu_sicaklik_uyari_c, 1.0);
        let gpu_kritik = spin_olustur(baslangic.gpu_sicaklik_kritik_c, 1.0);
        let gpu_uyari_satir =
            spin_satiri_ekle(&ust_bar_grup, m.ayarlar_esik_gpu_uyari, None, &gpu_uyari);
        let gpu_kritik_satir =
            spin_satiri_ekle(&ust_bar_grup, m.ayarlar_esik_gpu_kritik, None, &gpu_kritik);
        gpu_uyari_satir.set_visible(gpu_var);
        gpu_kritik_satir.set_visible(gpu_var);
        esik_ciftini_bagla(
            &gpu_uyari,
            &gpu_kritik,
            "gpu_sicaklik_uyari_c",
            "gpu_sicaklik_kritik_c",
            &senkron,
            &gecikmeli_yaz,
        );

        // --- c) Kara kutu ---
        let kara_kutu_grup = adw::PreferencesGroup::new();
        kara_kutu_grup.set_title(m.ayarlar_grup_kara_kutu);

        let kara_kutu_acik = gtk::Switch::new();
        kara_kutu_acik.set_valign(gtk::Align::Center);
        kara_kutu_acik.set_active(baslangic.kara_kutu.acik);
        let kara_kutu_satir = adw::ActionRow::builder()
            .title(glib::markup_escape_text(m.ayarlar_kara_kutu_acik))
            .subtitle(glib::markup_escape_text(m.ayarlar_kara_kutu_acik_alt))
            .build();
        kara_kutu_satir.add_suffix(&kara_kutu_acik);
        kara_kutu_satir.set_activatable_widget(Some(&kara_kutu_acik));
        kara_kutu_grup.add(&kara_kutu_satir);

        let ayrinti_saat = spin_olustur(baslangic.kara_kutu.ayrinti_saat, 1.0);
        spin_satiri_ekle(
            &kara_kutu_grup,
            m.ayarlar_kara_kutu_ayrinti,
            Some(m.ayarlar_kara_kutu_ayrinti_alt),
            &ayrinti_saat,
        );
        tek_spin_bagla(
            &ayrinti_saat,
            "kara_kutu",
            "ayrinti_saat",
            &senkron,
            &gecikmeli_yaz,
        );

        let ozet_gun = spin_olustur(baslangic.kara_kutu.ozet_gun, 1.0);
        spin_satiri_ekle(
            &kara_kutu_grup,
            m.ayarlar_kara_kutu_ozet,
            Some(m.ayarlar_kara_kutu_ozet_alt),
            &ozet_gun,
        );
        tek_spin_bagla(
            &ozet_gun,
            "kara_kutu",
            "ozet_gun",
            &senkron,
            &gecikmeli_yaz,
        );

        let en_cok_mb = spin_olustur(baslangic.kara_kutu.en_cok_mb, 8.0);
        spin_satiri_ekle(
            &kara_kutu_grup,
            m.ayarlar_kara_kutu_en_cok,
            Some(m.ayarlar_kara_kutu_en_cok_alt),
            &en_cok_mb,
        );
        tek_spin_bagla(
            &en_cok_mb,
            "kara_kutu",
            "en_cok_mb",
            &senkron,
            &gecikmeli_yaz,
        );

        let sil_dugme = gtk::Button::with_label(m.ayarlar_kara_kutu_sil);
        sil_dugme.add_css_class("destructive-action");
        sil_dugme.set_valign(gtk::Align::Center);
        sil_dugme.set_sensitive(!silme_suruyor);
        {
            let sil_k = kaydi_sil;
            sil_dugme.connect_clicked(move |_| sil_k());
        }
        let sil_satir = adw::ActionRow::builder()
            .title(glib::markup_escape_text(m.ayarlar_kara_kutu_sil))
            .subtitle(glib::markup_escape_text(m.ayarlar_kara_kutu_sil_alt))
            .build();
        sil_satir.add_suffix(&sil_dugme);
        sil_satir.set_activatable_widget(Some(&sil_dugme));
        kara_kutu_grup.add(&sil_satir);

        // --- d) Bildirimler ---
        let bildirim_grup = adw::PreferencesGroup::new();
        bildirim_grup.set_title(m.ayarlar_grup_bildirim);

        let bildirim_acik = gtk::Switch::new();
        bildirim_acik.set_valign(gtk::Align::Center);
        bildirim_acik.set_active(baslangic.bildirim.acik);
        let bildirim_ozet = bildirim_ozet_cumlesi(&baslangic.bildirim, dil, m);
        let bildirim_satir = adw::ActionRow::builder()
            .title(glib::markup_escape_text(m.ayarlar_bildirim_acik))
            .subtitle(glib::markup_escape_text(&bildirim_ozet))
            .build();
        bildirim_satir.add_suffix(&bildirim_acik);
        bildirim_satir.set_activatable_widget(Some(&bildirim_acik));
        bildirim_grup.add(&bildirim_satir);
        {
            let senk = senkron.clone();
            let yaz = anlik_yaz.clone();
            bildirim_acik.connect_state_set(move |_, acik| {
                if !senk.get() {
                    yaz("bildirim", "acik", Deger::Mantik(acik));
                }
                glib::Propagation::Proceed
            });
        }

        let bildirim_kara_kutu_not = gtk::Label::new(None);
        bildirim_kara_kutu_not.set_text(m.ayarlar_kara_kutu_kapali_bildirim);
        bildirim_kara_kutu_not.set_xalign(0.0);
        bildirim_kara_kutu_not.set_wrap(true);
        bildirim_kara_kutu_not.set_margin_top(6);
        bildirim_kara_kutu_not.add_css_class("soluk-yazi");
        bildirim_kara_kutu_not.set_visible(!baslangic.kara_kutu.acik);
        bildirim_grup.add(&bildirim_kara_kutu_not);

        // --- e) ROS kaydı (yalnız demo veya ros_var_mi()) ---
        let (ros_grup, ros) = if ros_goster {
            let r = ros_bolumu_kur(
                baslangic,
                m,
                &senkron,
                &anlik_yaz,
                &gecikmeli_yaz,
                &gecikmeli_iptal,
            );
            let g = r.grup.clone();
            (Some(g), Some(r))
        } else {
            (None, None)
        };

        // Kara kutu anahtarı değişince Bildirim ve ROS notlarını zayıf başvuruyla güncelle.
        {
            let senk = senkron.clone();
            let yaz = anlik_yaz.clone();
            let b_not = bildirim_kara_kutu_not.downgrade();
            let r_not = ros.as_ref().map(|r| r.kara_kutu_not.downgrade());
            kara_kutu_acik.connect_state_set(move |_, acik| {
                if let Some(n) = b_not.upgrade() {
                    n.set_visible(!acik);
                }
                if let Some(ref rn) = r_not {
                    if let Some(n) = rn.upgrade() {
                        n.set_visible(!acik);
                    }
                }
                if !senk.get() {
                    yaz("kara_kutu", "acik", Deger::Mantik(acik));
                }
                glib::Propagation::Proceed
            });
        }

        // --- g) Yüzen gösterge ---
        let yuzen_grup = adw::PreferencesGroup::new();
        yuzen_grup.set_title(m.ayarlar_grup_yuzen);
        yuzen_grup.set_description(Some(&glib::markup_escape_text(m.ayarlar_yuzen_not)));

        let yuzen_ac_dugme = gtk::Button::with_label(m.ayarlar_yuzen_ac_dugme);
        yuzen_ac_dugme.set_valign(gtk::Align::Center);
        {
            let mini_k = mini_ac;
            yuzen_ac_dugme.connect_clicked(move |_| mini_k());
        }
        let yuzen_ac_satir = adw::ActionRow::builder()
            .title(glib::markup_escape_text(m.ayarlar_yuzen_ac))
            .build();
        yuzen_ac_satir.add_suffix(&yuzen_ac_dugme);
        yuzen_ac_satir.set_activatable_widget(Some(&yuzen_ac_dugme));
        yuzen_grup.add(&yuzen_ac_satir);

        let grafik_sn = spin_olustur(baslangic.yuzen_gosterge.grafik_sn, 5.0);
        spin_satiri_ekle(&yuzen_grup, m.ayarlar_yuzen_grafik, None, &grafik_sn);
        tek_spin_bagla(
            &grafik_sn,
            "yuzen_gosterge",
            "grafik_sn",
            &senkron,
            &gecikmeli_yaz,
        );

        let yoklama_ms = spin_olustur(baslangic.yuzen_gosterge.yoklama_ms, 50.0);
        spin_satiri_ekle(&yuzen_grup, m.ayarlar_yuzen_yoklama, None, &yoklama_ms);
        tek_spin_bagla(
            &yoklama_ms,
            "yuzen_gosterge",
            "yoklama_ms",
            &senkron,
            &gecikmeli_yaz,
        );

        let fps_yenileme_ms = spin_olustur(baslangic.yuzen_gosterge.fps_yenileme_ms, 100.0);
        spin_satiri_ekle(&yuzen_grup, m.ayarlar_yuzen_fps, None, &fps_yenileme_ms);
        tek_spin_bagla(
            &fps_yenileme_ms,
            "yuzen_gosterge",
            "fps_yenileme_ms",
            &senkron,
            &gecikmeli_yaz,
        );

        Self {
            ust_bar_grup,
            kara_kutu_grup,
            bildirim_grup,
            ros_grup,
            yuzen_grup,
            senkron,
            demo,
            gpu_goster,
            gpu_secimi_satir,
            cpu_uyari,
            cpu_kritik,
            gpu_uyari_satir,
            gpu_kritik_satir,
            gpu_uyari,
            gpu_kritik,
            kara_kutu_acik,
            ayrinti_saat,
            ozet_gun,
            en_cok_mb,
            sil_dugme,
            bildirim_acik,
            bildirim_satir,
            bildirim_kara_kutu_not,
            ros,
            grafik_sn,
            yoklama_ms,
            fps_yenileme_ms,
            dil,
            m,
        }
    }

    pub fn gpu_gorunurluk_ayarla(&self, gpu_sayisi: usize) {
        let gpu_var = gpu_sayisi >= 1;
        self.gpu_uyari_satir.set_visible(gpu_var);
        self.gpu_kritik_satir.set_visible(gpu_var);
        self.gpu_secimi_satir
            .set_visible(gpu_secimi_gorunur_mu(gpu_sayisi, self.demo));
    }

    pub fn sil_dugme_etkin(&self, etkin: bool) {
        self.sil_dugme.set_sensitive(etkin);
    }

    /// Elle yazılıp Enter'a basılmamış tüm etkin sayı kutularını işleyip değişiklik kuyruğuna düşürür.
    pub fn spinleri_guncelle(&self) {
        for spin in [
            &self.cpu_uyari,
            &self.cpu_kritik,
            &self.gpu_uyari,
            &self.gpu_kritik,
            &self.ayrinti_saat,
            &self.ozet_gun,
            &self.en_cok_mb,
            &self.grafik_sn,
            &self.yoklama_ms,
            &self.fps_yenileme_ms,
        ] {
            if spin.is_sensitive() {
                spin.update();
            }
        }
    }

    /// Dosya bozuksa `ayar.yaml`'a bağlı tüm bölümleri etkisizleştirir.
    pub fn dosya_etkin_ayarla(&self, etkin: bool) {
        self.ust_bar_grup.set_sensitive(etkin);
        self.kara_kutu_grup.set_sensitive(etkin);
        self.bildirim_grup.set_sensitive(etkin);
        if let Some(ref r) = self.ros_grup {
            r.set_sensitive(etkin);
        }
        self.yuzen_grup.set_sensitive(etkin);
    }

    /// Arka plandan hesaplanan sınırları tüm sayı kutularına ve ROS domain alanına uygular.
    pub fn sinirlari_uygula(&self, sinirlar: &SayiSinirlari, ayar: &Ayar, dosya_etkin: bool) {
        self.senkron.set(true);
        spin_sinirla(
            &self.cpu_uyari,
            sinirlar.cpu_uyari,
            ayar.cpu_sicaklik_uyari_c,
            dosya_etkin,
        );
        spin_sinirla(
            &self.cpu_kritik,
            sinirlar.cpu_kritik,
            ayar.cpu_sicaklik_kritik_c,
            dosya_etkin,
        );
        spin_sinirla(
            &self.gpu_uyari,
            sinirlar.gpu_uyari,
            ayar.gpu_sicaklik_uyari_c,
            dosya_etkin,
        );
        spin_sinirla(
            &self.gpu_kritik,
            sinirlar.gpu_kritik,
            ayar.gpu_sicaklik_kritik_c,
            dosya_etkin,
        );
        spin_sinirla(
            &self.ayrinti_saat,
            sinirlar.ayrinti_saat,
            ayar.kara_kutu.ayrinti_saat,
            dosya_etkin,
        );
        spin_sinirla(
            &self.ozet_gun,
            sinirlar.ozet_gun,
            ayar.kara_kutu.ozet_gun,
            dosya_etkin,
        );
        spin_sinirla(
            &self.en_cok_mb,
            sinirlar.en_cok_mb,
            ayar.kara_kutu.en_cok_mb,
            dosya_etkin,
        );
        spin_sinirla(
            &self.grafik_sn,
            sinirlar.grafik_sn,
            ayar.yuzen_gosterge.grafik_sn,
            dosya_etkin,
        );
        spin_sinirla(
            &self.yoklama_ms,
            sinirlar.yoklama_ms,
            ayar.yuzen_gosterge.yoklama_ms,
            dosya_etkin,
        );
        spin_sinirla(
            &self.fps_yenileme_ms,
            sinirlar.fps_yenileme_ms,
            ayar.yuzen_gosterge.fps_yenileme_ms,
            dosya_etkin,
        );
        if let Some(ref r) = self.ros {
            r.domain_sinir.set(Some(sinirlar.ros_domain_id));
            r.domain_girdi.set_sensitive(dosya_etkin);
        }
        self.senkron.set(false);
    }

    /// Dosyadan okunan tüm gerçek değerleri yeniden yazma tetiklemeden denetimlere yansıtır.
    pub fn ayar_uygula(&self, ayar: &Ayar) {
        self.senkron.set(true);

        self.gpu_goster.set_active(ayar.gpu_goster);
        self.gpu_secimi_satir
            .set_selected(gpu_secimi_indeksi(ayar.gpu_secimi));
        self.gpu_secimi_satir.set_sensitive(ayar.gpu_goster);
        self.cpu_uyari.set_value(ayar.cpu_sicaklik_uyari_c as f64);
        self.cpu_kritik.set_value(ayar.cpu_sicaklik_kritik_c as f64);
        self.gpu_uyari.set_value(ayar.gpu_sicaklik_uyari_c as f64);
        self.gpu_kritik.set_value(ayar.gpu_sicaklik_kritik_c as f64);

        self.kara_kutu_acik.set_active(ayar.kara_kutu.acik);
        self.ayrinti_saat
            .set_value(ayar.kara_kutu.ayrinti_saat as f64);
        self.ozet_gun.set_value(ayar.kara_kutu.ozet_gun as f64);
        self.en_cok_mb.set_value(ayar.kara_kutu.en_cok_mb as f64);

        self.bildirim_acik.set_active(ayar.bildirim.acik);
        let ozet = bildirim_ozet_cumlesi(&ayar.bildirim, self.dil, self.m);
        self.bildirim_satir
            .set_subtitle(&glib::markup_escape_text(&ozet));
        self.bildirim_kara_kutu_not
            .set_visible(!ayar.kara_kutu.acik);

        if let Some(ref r) = self.ros {
            r.kara_kutu_not.set_visible(!ayar.kara_kutu.acik);
            r.ros_kaydi.set_active(ayar.kara_kutu.ros_kaydi);
            r.domain_yansit(ayar.kara_kutu.ros_domain_id);
            r.topicleri_yenile(&ayar.kara_kutu.ros_topicleri);
        }

        self.grafik_sn
            .set_value(ayar.yuzen_gosterge.grafik_sn as f64);
        self.yoklama_ms
            .set_value(ayar.yuzen_gosterge.yoklama_ms as f64);
        self.fps_yenileme_ms
            .set_value(ayar.yuzen_gosterge.fps_yenileme_ms as f64);

        self.senkron.set(false);
    }

    /// Yazma hatasında yalnızca başarısız olan anahtarın denetimini dosyadaki gerçek değerine
    /// döndürür; başka anahtarlardaki bekleyen 500 ms değişikliklere dokunmaz.
    pub fn anahtari_geri_al(&self, bolum: &str, anahtar: &str, ayar: &Ayar) {
        self.senkron.set(true);
        match (bolum, anahtar) {
            ("ust_bar", "gpu_goster") => {
                self.gpu_goster.set_active(ayar.gpu_goster);
                self.gpu_secimi_satir.set_sensitive(ayar.gpu_goster);
            }
            ("ust_bar", "gpu_secimi") => {
                self.gpu_secimi_satir
                    .set_selected(gpu_secimi_indeksi(ayar.gpu_secimi));
            }
            ("esikler", "cpu_sicaklik_uyari_c") => {
                self.cpu_uyari.set_value(ayar.cpu_sicaklik_uyari_c as f64);
            }
            ("esikler", "cpu_sicaklik_kritik_c") => {
                self.cpu_kritik.set_value(ayar.cpu_sicaklik_kritik_c as f64);
            }
            ("esikler", "gpu_sicaklik_uyari_c") => {
                self.gpu_uyari.set_value(ayar.gpu_sicaklik_uyari_c as f64);
            }
            ("esikler", "gpu_sicaklik_kritik_c") => {
                self.gpu_kritik.set_value(ayar.gpu_sicaklik_kritik_c as f64);
            }
            ("kara_kutu", "acik") => {
                self.kara_kutu_acik.set_active(ayar.kara_kutu.acik);
                self.bildirim_kara_kutu_not
                    .set_visible(!ayar.kara_kutu.acik);
                if let Some(ref r) = self.ros {
                    r.kara_kutu_not.set_visible(!ayar.kara_kutu.acik);
                }
            }
            ("kara_kutu", "ayrinti_saat") => {
                self.ayrinti_saat
                    .set_value(ayar.kara_kutu.ayrinti_saat as f64);
            }
            ("kara_kutu", "ozet_gun") => {
                self.ozet_gun.set_value(ayar.kara_kutu.ozet_gun as f64);
            }
            ("kara_kutu", "en_cok_mb") => {
                self.en_cok_mb.set_value(ayar.kara_kutu.en_cok_mb as f64);
            }
            ("kara_kutu", "ros_kaydi") => {
                if let Some(ref r) = self.ros {
                    r.ros_kaydi.set_active(ayar.kara_kutu.ros_kaydi);
                }
            }
            ("kara_kutu", "ros_topicleri") => {
                if let Some(ref r) = self.ros {
                    r.topicleri_yenile(&ayar.kara_kutu.ros_topicleri);
                }
            }
            ("kara_kutu", "ros_domain_id") => {
                if let Some(ref r) = self.ros {
                    r.domain_yansit(ayar.kara_kutu.ros_domain_id);
                }
            }
            ("bildirim", "acik") => self.bildirim_acik.set_active(ayar.bildirim.acik),
            ("yuzen_gosterge", "grafik_sn") => {
                self.grafik_sn
                    .set_value(ayar.yuzen_gosterge.grafik_sn as f64);
            }
            ("yuzen_gosterge", "yoklama_ms") => {
                self.yoklama_ms
                    .set_value(ayar.yuzen_gosterge.yoklama_ms as f64);
            }
            ("yuzen_gosterge", "fps_yenileme_ms") => {
                self.fps_yenileme_ms
                    .set_value(ayar.yuzen_gosterge.fps_yenileme_ms as f64);
            }
            _ => {}
        }
        self.senkron.set(false);
    }
}

fn tek_spin_bagla(
    spin: &gtk::SpinButton,
    bolum: &'static str,
    anahtar: &'static str,
    senkron: &Rc<Cell<bool>>,
    gecikmeli_yaz: &GecikmeliYazFn,
) {
    let senk = senkron.clone();
    let yaz = gecikmeli_yaz.clone();
    spin.connect_value_changed(move |s| {
        if senk.get() {
            return;
        }
        yaz(bolum, anahtar, Deger::Sayi(s.value_as_int().max(0) as u64));
    });
}

fn esik_ciftini_bagla(
    uyari_spin: &gtk::SpinButton,
    kritik_spin: &gtk::SpinButton,
    uyari_anahtar: &'static str,
    kritik_anahtar: &'static str,
    senkron: &Rc<Cell<bool>>,
    gecikmeli_yaz: &GecikmeliYazFn,
) {
    {
        let senk = senkron.clone();
        let yaz = gecikmeli_yaz.clone();
        let k_zayif = kritik_spin.downgrade();
        uyari_spin.connect_value_changed(move |u_spin| {
            if senk.get() {
                return;
            }
            let Some(k_spin) = k_zayif.upgrade() else {
                return;
            };
            let u = u_spin.value_as_int().max(0) as u64;
            let k = k_spin.value_as_int().max(0) as u64;
            let (yeni_u, yeni_k) = esik_it_uyari(u, k);
            if yeni_k != k {
                senk.set(true);
                k_spin.set_value(yeni_k as f64);
                senk.set(false);
                yaz("esikler", uyari_anahtar, Deger::Sayi(yeni_u));
                yaz("esikler", kritik_anahtar, Deger::Sayi(yeni_k));
            } else {
                yaz("esikler", uyari_anahtar, Deger::Sayi(yeni_u));
            }
        });
    }

    {
        let senk = senkron.clone();
        let yaz = gecikmeli_yaz.clone();
        let u_zayif = uyari_spin.downgrade();
        kritik_spin.connect_value_changed(move |k_spin| {
            if senk.get() {
                return;
            }
            let Some(u_spin) = u_zayif.upgrade() else {
                return;
            };
            let u = u_spin.value_as_int().max(0) as u64;
            let k = k_spin.value_as_int().max(0) as u64;
            let (yeni_u, yeni_k) = esik_it_kritik(u, k);
            if yeni_u != u {
                senk.set(true);
                u_spin.set_value(yeni_u as f64);
                senk.set(false);
                yaz("esikler", uyari_anahtar, Deger::Sayi(yeni_u));
                yaz("esikler", kritik_anahtar, Deger::Sayi(yeni_k));
            } else {
                yaz("esikler", kritik_anahtar, Deger::Sayi(yeni_k));
            }
        });
    }
}

fn ros_bolumu_kur(
    baslangic: &Ayar,
    m: &'static Metin,
    senkron: &Rc<Cell<bool>>,
    anlik_yaz: &AnlikYazFn,
    gecikmeli_yaz: &GecikmeliYazFn,
    gecikmeli_iptal: &GecikmeliIptalFn,
) -> RosDenetimleri {
    let grup = adw::PreferencesGroup::new();
    grup.set_title(m.ayarlar_grup_ros);

    let kara_kutu_not = gtk::Label::new(None);
    kara_kutu_not.set_text(m.ayarlar_kara_kutu_kapali_ros);
    kara_kutu_not.set_xalign(0.0);
    kara_kutu_not.set_wrap(true);
    kara_kutu_not.set_margin_bottom(8);
    kara_kutu_not.add_css_class("soluk-yazi");
    kara_kutu_not.set_visible(!baslangic.kara_kutu.acik);
    grup.add(&kara_kutu_not);

    let ros_kaydi = gtk::Switch::new();
    ros_kaydi.set_valign(gtk::Align::Center);
    ros_kaydi.set_active(baslangic.kara_kutu.ros_kaydi);
    let ros_satir = adw::ActionRow::builder()
        .title(glib::markup_escape_text(m.ayarlar_ros_acik))
        .subtitle(glib::markup_escape_text(m.ayarlar_ros_acik_alt))
        .build();
    ros_satir.add_suffix(&ros_kaydi);
    ros_satir.set_activatable_widget(Some(&ros_kaydi));
    grup.add(&ros_satir);
    {
        let senk = senkron.clone();
        let yaz = anlik_yaz.clone();
        ros_kaydi.connect_state_set(move |_, acik| {
            if !senk.get() {
                yaz("kara_kutu", "ros_kaydi", Deger::Mantik(acik));
            }
            glib::Propagation::Proceed
        });
    }

    // ROS ağ numarası (ROS_DOMAIN_ID)
    let domain_girdi = gtk::Entry::new();
    domain_girdi.set_valign(gtk::Align::Center);
    domain_girdi.set_width_chars(8);
    domain_girdi.set_max_width_chars(8);
    domain_girdi.set_placeholder_text(Some(m.ayarlar_ros_domain_yer_tutucu));
    domain_girdi.set_sensitive(false);
    if let Some(id) = baslangic.kara_kutu.ros_domain_id {
        domain_girdi.set_text(&id.to_string());
    }
    let domain_satir = adw::ActionRow::builder()
        .title(glib::markup_escape_text(m.ayarlar_ros_domain_baslik))
        .subtitle(glib::markup_escape_text(m.ayarlar_ros_domain_alt))
        .build();
    domain_satir.add_suffix(&domain_girdi);
    domain_satir.set_activatable_widget(Some(&domain_girdi));
    grup.add(&domain_satir);

    let domain_hata = gtk::Label::new(None);
    domain_hata.set_xalign(0.0);
    domain_hata.set_wrap(true);
    domain_hata.set_margin_top(4);
    domain_hata.set_margin_bottom(4);
    domain_hata.add_css_class("durum-kritik");
    domain_hata.add_css_class("soluk-yazi");
    domain_hata.set_visible(false);
    grup.add(&domain_hata);

    let domain_sinir: Rc<Cell<Option<(u64, u64)>>> = Rc::new(Cell::new(None));
    {
        let senk = senkron.clone();
        let sinir_k = domain_sinir.clone();
        let hata_zayif = domain_hata.downgrade();
        let yaz_g = gecikmeli_yaz.clone();
        let iptal_g = gecikmeli_iptal.clone();
        domain_girdi.connect_changed(move |g| {
            if senk.get() {
                return;
            }
            let Some((en_az, en_cok)) = sinir_k.get() else {
                return;
            };
            match ros_domain_coz(&g.text(), en_az, en_cok) {
                Ok(None) => {
                    if let Some(h) = hata_zayif.upgrade() {
                        h.set_visible(false);
                    }
                    yaz_g("kara_kutu", "ros_domain_id", Deger::VarsayilanaDon);
                }
                Ok(Some(n)) => {
                    if let Some(h) = hata_zayif.upgrade() {
                        h.set_visible(false);
                    }
                    yaz_g("kara_kutu", "ros_domain_id", Deger::Sayi(n));
                }
                Err(h) => {
                    iptal_g("kara_kutu", "ros_domain_id");
                    if let Some(etiket) = hata_zayif.upgrade() {
                        etiket.set_text(&h.mesaj(m));
                        etiket.set_visible(true);
                    }
                }
            }
        });
    }

    // Topic ekleme satırı
    let topic_girdi = gtk::Entry::new();
    topic_girdi.set_valign(gtk::Align::Center);
    topic_girdi.set_width_chars(16);
    topic_girdi.set_placeholder_text(Some(m.ayarlar_ros_topic_yer_tutucu));

    let topic_ekle_dugme = gtk::Button::with_label(m.ayarlar_ros_topic_ekle_dugme);
    topic_ekle_dugme.set_valign(gtk::Align::Center);

    let ekle_kutu = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    ekle_kutu.set_valign(gtk::Align::Center);
    ekle_kutu.append(&topic_girdi);
    ekle_kutu.append(&topic_ekle_dugme);

    let topic_alt = doldur(
        m.ayarlar_ros_topic_ekle_alt,
        &[("sinir", &EN_COK_ROS_TOPIC.to_string())],
    );
    let topic_ekle_satir = adw::ActionRow::builder()
        .title(glib::markup_escape_text(m.ayarlar_ros_topic_ekle_baslik))
        .subtitle(glib::markup_escape_text(&topic_alt))
        .build();
    topic_ekle_satir.add_suffix(&ekle_kutu);
    topic_ekle_satir.set_activatable_widget(Some(&topic_girdi));
    grup.add(&topic_ekle_satir);

    let topic_hata = gtk::Label::new(None);
    topic_hata.set_xalign(0.0);
    topic_hata.set_wrap(true);
    topic_hata.set_margin_top(4);
    topic_hata.set_margin_bottom(4);
    topic_hata.add_css_class("durum-kritik");
    topic_hata.add_css_class("soluk-yazi");
    topic_hata.set_visible(false);
    grup.add(&topic_hata);

    let topicler = Rc::new(RefCell::new(baslangic.kara_kutu.ros_topicleri.clone()));
    let topic_satirlari = Rc::new(RefCell::new(Vec::new()));

    let topic_gorunumu = TopicListeZayif {
        grup: grup.downgrade(),
        topicler: Rc::downgrade(&topicler),
        satirlar: Rc::downgrade(&topic_satirlari),
        topic_hata: topic_hata.downgrade(),
        topic_girdi: topic_girdi.downgrade(),
        topic_ekle_dugme: topic_ekle_dugme.downgrade(),
        anlik_yaz: anlik_yaz.clone(),
        m,
    };

    let ekle_islevi: Rc<dyn Fn()> = {
        let gorunum = topic_gorunumu.clone();
        Rc::new(move || {
            let (Some(girdi), Some(topicler_rc)) =
                (gorunum.topic_girdi.upgrade(), gorunum.topicler.upgrade())
            else {
                return;
            };
            let ham = girdi.text();
            let eklenen = {
                let mevcut = topicler_rc.borrow();
                topic_ekle_denetle(&mevcut, &ham)
            };
            match eklenen {
                Ok(yeni_topic) => {
                    let yeni_liste = {
                        let mut liste = topicler_rc.borrow_mut();
                        liste.push(yeni_topic);
                        liste.clone()
                    };
                    girdi.set_text("");
                    if let Some(hata) = gorunum.topic_hata.upgrade() {
                        hata.set_visible(false);
                    }
                    gorunum.yeniden_ciz();
                    (gorunum.anlik_yaz)("kara_kutu", "ros_topicleri", Deger::Liste(yeni_liste));
                }
                Err(h) => {
                    if let Some(hata) = gorunum.topic_hata.upgrade() {
                        hata.set_text(&h.mesaj(m));
                        hata.set_visible(true);
                    }
                }
            }
        })
    };

    {
        let f = ekle_islevi.clone();
        topic_ekle_dugme.connect_clicked(move |_| f());
    }
    {
        let f = ekle_islevi;
        topic_girdi.connect_activate(move |_| f());
    }

    topic_gorunumu.yeniden_ciz();
    RosDenetimleri {
        grup,
        kara_kutu_not,
        ros_kaydi,
        domain_girdi,
        domain_hata,
        domain_sinir,
        topicler,
        _topic_satirlari: topic_satirlari,
        topic_gorunumu,
    }
}
