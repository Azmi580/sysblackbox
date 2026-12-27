//! Sistem raporu penceresi ve saf rapor oluşturma yardımcıları.
//!
//! Rapor yalnızca burada görüntülenir ve kullanıcı isterse panoya kopyalanır;
//! dosyaya yazılmaz, ağa gönderilmez, kişisel kimlik alanları hiç toplanmaz.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use adw::prelude::*;
use gtk::{gdk, glib};

use kaynaklar::rapor::{
    markdown, Basliklar, DiskTuru, EkranKarti, Ortam, Oturum, RaporDiski, SistemRaporu,
};
use ortak::islem::proc::ProcTarayici;
use ortak::islem::uygulama::UygulamaDizini;
use ortak::metin::{metin, Dil, Metin};
use ortak::olcum::AjanOlcumu;

use crate::sayfalar::ozet::islemlerden_programlar;

const DEMO_PROGRAMLAR: &[&str] = &["firefox", "code", "gnome-shell", "rustc", "pipewire"];

pub fn rapor_basliklari(m: &'static Metin) -> Basliklar<'static> {
    Basliklar {
        rapor: m.rapor_pencere_baslik,
        dagitim: m.rapor_baslik_dagitim,
        cekirdek: m.rapor_baslik_cekirdek,
        oturum: m.rapor_baslik_oturum,
        masaustu: m.rapor_baslik_masaustu,
        islemci: m.sayfa_cpu,
        ekran_karti: m.sayfa_gpu,
        surucu: m.rapor_baslik_surucu,
        ram: m.islem_sutun_ram,
        takas: m.gecmis_an_takas,
        disk: m.sayfa_disk,
        cikarilabilir: m.rapor_baslik_cikarilabilir,
        son_olcum: m.rapor_baslik_son_olcum,
        programlar: m.grup_programlar,
    }
}

/// Raporu Markdown metnine çevirir; `programlari_ekle` kapalıyken program adları girmez.
pub fn rapor_metni_olustur(
    temel: &SistemRaporu,
    programlari_ekle: bool,
    program_adlari: &[String],
    dil: Dil,
) -> String {
    let m = metin(dil);
    let basliklar = rapor_basliklari(m);
    if programlari_ekle && !program_adlari.is_empty() {
        let ekli = temel.clone().programlarla(program_adlari);
        markdown(&ekli, &basliklar, dil)
    } else if temel.programlar.is_empty() {
        markdown(temel, &basliklar, dil)
    } else {
        let temiz = SistemRaporu {
            programlar: Vec::new(),
            ..temel.clone()
        };
        markdown(&temiz, &basliklar, dil)
    }
}

/// Program adlarından yinelenmeyen kısa ad listesi çıkarır.
pub fn benzersiz_program_adlari<I, S>(adlar: I) -> Vec<String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut gorulen = HashSet::new();
    let mut sonuc = Vec::new();
    for ham in adlar {
        let kisa = ham.as_ref().rsplit('/').next().unwrap_or("").trim();
        if kisa.is_empty() {
            continue;
        }
        if gorulen.insert(kisa.to_owned()) {
            sonuc.push(kisa.to_owned());
        }
    }
    sonuc
}

/// `--demo` ve `--demo-sorun` için gerçek sisteme dokunmayan belirlenimli donanım raporu.
pub fn demo_rapor_uret(son_olcum: Option<&AjanOlcumu>) -> SistemRaporu {
    let gib: u64 = 1024 * 1024 * 1024;
    let temel = SistemRaporu {
        dagitim: Some("Ubuntu 22.04.5 LTS".to_owned()),
        cekirdek: Some("6.8.0-45-generic".to_owned()),
        oturum: Some(Oturum::Wayland),
        masaustu: Some("ubuntu:GNOME".to_owned()),
        cpu: Some("AMD Ryzen 7 5800X 8-Core Processor".to_owned()),
        mantiksal_islemci: Some(16),
        gpular: vec![EkranKarti {
            ad: "NVIDIA GeForce RTX 3060 Ti".to_owned(),
            surucu: Some("nvidia".to_owned()),
            surucu_surumu: Some("535.183.01".to_owned()),
        }],
        ram: Some(32 * gib),
        takas: Some(8 * gib),
        diskler: vec![
            RaporDiski {
                tur: DiskTuru::Nvme,
                boyut: 1000 * gib,
            },
            RaporDiski {
                tur: DiskTuru::Ssd,
                boyut: 500 * gib,
            },
        ],
        olcum: None,
        programlar: Vec::new(),
    };
    match son_olcum {
        Some(o) => temel.olcumle(o),
        None => temel,
    }
}

fn demo_program_adlari() -> Vec<String> {
    DEMO_PROGRAMLAR.iter().map(|s| (*s).to_owned()).collect()
}

/// Açık pencere varsa öne getirir; yoksa tek bir kipsel sistem raporu penceresi açar.
pub struct RaporYoneticisi {
    acik: Rc<RefCell<Option<adw::Window>>>,
}

impl RaporYoneticisi {
    pub fn yeni() -> Self {
        Self {
            acik: Rc::new(RefCell::new(None)),
        }
    }

    pub fn ac_veya_one_getir(
        &self,
        ana_pencere: &adw::ApplicationWindow,
        dil: Dil,
        demo: bool,
        son_olcum: Option<AjanOlcumu>,
    ) {
        if let Ok(mevcut) = self.acik.try_borrow() {
            if let Some(ref p) = *mevcut {
                p.present();
                return;
            }
        }
        let yeni = rapor_penceresi_kur(ana_pencere, dil, demo, son_olcum, self.acik.clone());
        if let Ok(mut mevcut) = self.acik.try_borrow_mut() {
            *mevcut = Some(yeni.clone());
        }
        yeni.present();
    }
}

struct PencereIci {
    dil: Dil,
    demo: bool,
    temel_rapor: Option<SistemRaporu>,
    programlari_ekle: bool,
    program_adlari: Vec<String>,
    program_istek_no: u64,
    program_rx: Option<Receiver<(u64, Vec<String>)>>,
    metin_tampon: gtk::TextBuffer,
    kopyala_dugme: gtk::Button,
}

impl PencereIci {
    fn metni_yenile(&self) {
        let Some(ref temel) = self.temel_rapor else {
            return;
        };
        let icerik = rapor_metni_olustur(
            temel,
            self.programlari_ekle,
            &self.program_adlari,
            self.dil,
        );
        self.metin_tampon.set_text(&icerik);
        self.kopyala_dugme.set_sensitive(true);
    }
}

fn rapor_penceresi_kur(
    ana_pencere: &adw::ApplicationWindow,
    dil: Dil,
    demo: bool,
    son_olcum: Option<AjanOlcumu>,
    acik_slot: Rc<RefCell<Option<adw::Window>>>,
) -> adw::Window {
    let m = metin(dil);
    let pencere = adw::Window::builder()
        .transient_for(ana_pencere)
        .modal(true)
        .title(m.rapor_pencere_baslik)
        .default_width(640)
        .default_height(560)
        .width_request(360)
        .height_request(360)
        .build();

    if ana_pencere.has_css_class("koyu") {
        pencere.add_css_class("koyu");
    }

    let ana_kutu = gtk::Box::new(gtk::Orientation::Vertical, 0);

    let ust_bar = adw::HeaderBar::new();
    let baslik = adw::WindowTitle::new(m.rapor_pencere_baslik, "");
    ust_bar.set_title_widget(Some(&baslik));
    ana_kutu.append(&ust_bar);

    let icerik = gtk::Box::new(gtk::Orientation::Vertical, 12);
    icerik.set_margin_top(14);
    icerik.set_margin_bottom(14);
    icerik.set_margin_start(16);
    icerik.set_margin_end(16);
    icerik.set_vexpand(true);

    // Üst gizlilik açıklaması
    let gizlilik = gtk::Label::new(None);
    gizlilik.set_text(m.rapor_gizlilik_notu);
    gizlilik.set_xalign(0.0);
    gizlilik.set_wrap(true);
    gizlilik.add_css_class("soluk-yazi");
    icerik.append(&gizlilik);

    // Salt okunur, seçilebilir, eşaralıklı metin alanı
    let metin_alani = gtk::TextView::new();
    metin_alani.set_editable(false);
    metin_alani.set_cursor_visible(false);
    metin_alani.set_monospace(true);
    metin_alani.set_wrap_mode(gtk::WrapMode::WordChar);
    metin_alani.set_top_margin(10);
    metin_alani.set_bottom_margin(10);
    metin_alani.set_left_margin(12);
    metin_alani.set_right_margin(12);

    let metin_tampon = metin_alani.buffer();
    metin_tampon.set_text(m.rapor_hazirlaniyor);

    let kaydirma = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vexpand(true)
        .hexpand(true)
        .has_frame(true)
        .child(&metin_alani)
        .build();
    icerik.append(&kaydirma);

    // Kutu açılınca görünen tek cümlelik kişisel veri uyarısı
    let program_uyari = gtk::Label::new(None);
    program_uyari.set_text(m.rapor_program_uyari);
    program_uyari.set_xalign(0.0);
    program_uyari.set_wrap(true);
    program_uyari.add_css_class("soluk-yazi");
    program_uyari.set_visible(false);
    icerik.append(&program_uyari);

    // Alt satır (360 px'te taşmaz)
    let alt_akis = gtk::FlowBox::new();
    alt_akis.set_selection_mode(gtk::SelectionMode::None);
    alt_akis.set_homogeneous(false);
    alt_akis.set_column_spacing(12);
    alt_akis.set_row_spacing(8);
    alt_akis.set_min_children_per_line(1);
    alt_akis.set_max_children_per_line(2);

    let program_kutusu = gtk::CheckButton::with_label(m.rapor_program_ekle);
    program_kutusu.set_active(false);
    program_kutusu.set_hexpand(true);

    let kopyala_dugme = gtk::Button::with_label(m.rapor_kopyala);
    kopyala_dugme.add_css_class("suggested-action");
    kopyala_dugme.set_halign(gtk::Align::End);
    kopyala_dugme.set_sensitive(false);

    alt_akis.insert(&program_kutusu, -1);
    alt_akis.insert(&kopyala_dugme, -1);
    icerik.append(&alt_akis);

    ana_kutu.append(&icerik);
    pencere.set_content(Some(&ana_kutu));

    // Esc tuşu pencereyi kapatır
    let tus_denetleyici = gtk::EventControllerKey::new();
    {
        // Güçlü tutulursa pencere kendi denetleyicisi üzerinden kendini tutar ve kapanınca bırakılmaz.
        let p = pencere.downgrade();
        tus_denetleyici.connect_key_pressed(move |_, tus, _, _| {
            if tus == gdk::Key::Escape {
                if let Some(p) = p.upgrade() {
                    p.close();
                }
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        });
    }
    pencere.add_controller(tus_denetleyici);

    let durdur = Arc::new(AtomicBool::new(false));
    let ic = Rc::new(RefCell::new(PencereIci {
        dil,
        demo,
        temel_rapor: None,
        programlari_ekle: false,
        program_adlari: Vec::new(),
        program_istek_no: 0,
        program_rx: None,
        metin_tampon: metin_tampon.clone(),
        kopyala_dugme: kopyala_dugme.clone(),
    }));

    // Donanım raporunu bir kez hazırla (gerçek kipte arka plan iş parçacığında)
    let rapor_rx: Option<Receiver<SistemRaporu>> = if demo {
        let temel = demo_rapor_uret(son_olcum.as_ref());
        if let Ok(mut d) = ic.try_borrow_mut() {
            d.temel_rapor = Some(temel);
            d.metni_yenile();
        }
        None
    } else {
        let (tx, rx) = mpsc::sync_channel::<SistemRaporu>(1);
        let ortam = Ortam::surecten();
        let _ = thread::Builder::new()
            .name("sistem-raporu".to_owned())
            .spawn(move || {
                let mut r = SistemRaporu::topla(Path::new("/"), &ortam);
                if let Some(o) = son_olcum.as_ref() {
                    r = r.olcumle(o);
                }
                let _ = tx.try_send(r);
            });
        Some(rx)
    };

    // Program adlarını ekle / kaldır
    {
        let ic_k = ic.clone();
        let uyari = program_uyari.clone();
        let durdur_k = durdur.clone();
        program_kutusu.connect_toggled(move |kutu| {
            let acik = kutu.is_active();
            uyari.set_visible(acik);
            let Ok(mut d) = ic_k.try_borrow_mut() else {
                return;
            };
            d.programlari_ekle = acik;
            d.program_istek_no = d.program_istek_no.wrapping_add(1);
            let istek_no = d.program_istek_no;

            if !acik {
                // Kutu kapanınca program adları bellekten de atılır.
                d.program_adlari.clear();
                d.program_adlari.shrink_to_fit();
                d.program_rx = None;
                d.metni_yenile();
                return;
            }

            if d.demo {
                d.program_adlari = demo_program_adlari();
                d.metni_yenile();
            } else {
                let (tx, rx) = mpsc::sync_channel::<(u64, Vec<String>)>(1);
                let dur = durdur_k.clone();
                let _ = thread::Builder::new()
                    .name("rapor-programlar".to_owned())
                    .spawn(move || {
                        let adlar = program_adlarini_tara(&dur);
                        if !dur.load(Ordering::Relaxed) {
                            let _ = tx.try_send((istek_no, adlar));
                        }
                    });
                d.program_rx = Some(rx);
            }
        });
    }

    // Panoya kopyalama ve kısa "Kopyalandı" geri bildirimi
    {
        let tampon = metin_tampon;
        let kopya_sayac = Rc::new(Cell::new(0_u64));
        kopyala_dugme.connect_clicked(move |dugme| {
            let (bas, son) = tampon.bounds();
            let metin_s = tampon.text(&bas, &son, false);
            dugme.clipboard().set_text(metin_s.as_str());

            let yeni_no = kopya_sayac.get().wrapping_add(1);
            kopya_sayac.set(yeni_no);
            dugme.set_label(m.rapor_kopyalandi);

            let d_k = dugme.clone();
            let sayac_k = kopya_sayac.clone();
            glib::timeout_add_local_once(Duration::from_secs(2), move || {
                if sayac_k.get() == yeni_no {
                    d_k.set_label(m.rapor_kopyala);
                }
            });
        });
    }

    // Arka plan yanıtlarını toplayan hafif zamanlayıcı (pencere kapanınca durur)
    {
        let ic_k = ic.clone();
        let durdur_k = durdur.clone();
        let mut rapor_alici = rapor_rx;
        glib::timeout_add_local(Duration::from_millis(80), move || {
            if durdur_k.load(Ordering::Relaxed) {
                return glib::ControlFlow::Break;
            }
            let Ok(mut d) = ic_k.try_borrow_mut() else {
                return glib::ControlFlow::Continue;
            };
            if let Some(ref rx) = rapor_alici {
                if let Ok(temel) = rx.try_recv() {
                    d.temel_rapor = Some(temel);
                    d.metni_yenile();
                    rapor_alici = None;
                }
            }
            let mut program_geldi = None;
            if let Some(ref rx) = d.program_rx {
                if let Ok(sonuc) = rx.try_recv() {
                    program_geldi = Some(sonuc);
                }
            }
            if let Some((no, adlar)) = program_geldi {
                d.program_rx = None;
                if d.programlari_ekle && no == d.program_istek_no {
                    d.program_adlari = adlar;
                    d.metni_yenile();
                }
            }
            glib::ControlFlow::Continue
        });
    }

    // Kapanışta belleği temizle ve tek pencere yuvasını boşalt
    {
        let ic_k = ic;
        let durdur_k = durdur;
        pencere.connect_close_request(move |_| {
            durdur_k.store(true, Ordering::Relaxed);
            if let Ok(mut d) = ic_k.try_borrow_mut() {
                d.program_adlari.clear();
                d.program_adlari.shrink_to_fit();
                d.program_rx = None;
            }
            if let Ok(mut slot) = acik_slot.try_borrow_mut() {
                *slot = None;
            }
            glib::Propagation::Proceed
        });
    }

    pencere
}

fn program_adlarini_tara(durdur: &AtomicBool) -> Vec<String> {
    let uygulamalar = UygulamaDizini::default();
    let mut tarayici = ProcTarayici::yeni();
    let _ = tarayici.tara(&uygulamalar);
    for _ in 0..5 {
        if durdur.load(Ordering::Relaxed) {
            return Vec::new();
        }
        thread::sleep(Duration::from_millis(50));
    }
    if durdur.load(Ordering::Relaxed) {
        return Vec::new();
    }
    let islemler = tarayici.tara(&uygulamalar);
    let one_cikan = islemlerden_programlar(&islemler);
    benzersiz_program_adlari(one_cikan.iter().map(|p| p.ad.as_str()))
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn kutu_kapaliyken_program_adi_yok_acikken_var() {
        let temel = demo_rapor_uret(None);
        let adlar = benzersiz_program_adlari([
            "/usr/bin/firefox",
            "firefox",
            "rustc",
            "",
            "code",
        ]);
        assert_eq!(adlar, vec!["firefox", "rustc", "code"]);

        let kapali = rapor_metni_olustur(&temel, false, &adlar, Dil::Tr);
        assert!(!kapali.contains("firefox"));
        assert!(!kapali.contains("rustc"));
        assert!(!kapali.contains("## Programlar"));

        let acik = rapor_metni_olustur(&temel, true, &adlar, Dil::Tr);
        assert!(acik.contains("## Programlar"));
        assert!(acik.contains("- firefox"));
        assert!(acik.contains("- rustc"));
        assert!(acik.contains("- code"));
    }

    #[test]
    fn demo_raporu_iki_dilde_bos_degil() {
        let temel = demo_rapor_uret(None);
        let tr = rapor_metni_olustur(&temel, false, &[], Dil::Tr);
        let en = rapor_metni_olustur(&temel, false, &[], Dil::En);

        assert!(!tr.trim().is_empty());
        assert!(!en.trim().is_empty());
        assert!(tr.contains("# Sistem raporu"));
        assert!(en.contains("# System report"));
        assert!(tr.contains("Ubuntu 22.04.5 LTS"));
        assert!(en.contains("Ubuntu 22.04.5 LTS"));
    }
}
