//! Görünüm tercihi (tema, grafik paleti, dil) yönetimi ve başlık çubuğu menüsü.

use std::cell::{Cell, RefCell};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use adw::prelude::*;

use ortak::gorunum::{gorunum_yolu, Gorunum, Palet, Tema};
use ortak::metin::{doldur, metin, Dil, DilSecimi, Metin};

use crate::renk::RenkPaleti;

const EN_BUYUK_DIL_DOSYASI: u64 = 1024;
static AYAR_GECICI_SAYAC: AtomicU64 = AtomicU64::new(0);

/// `gorunum_yolu()` ile aynı ayar klasöründeki bir yan dosyanın yolunu döndürür.
pub(crate) fn ayar_dosyasi_yolu(dosya_adi: &str) -> Option<PathBuf> {
    Some(gorunum_yolu()?.with_file_name(dosya_adi))
}

/// Küçük metin ayar dosyasını normal dosya denetimi ve boyut sınırıyla okur.
pub(crate) fn kucuk_ayar_oku(yol: &Path, en_buyuk: u64) -> Option<String> {
    let meta = fs::metadata(yol).ok()?;
    if !meta.is_file() {
        return None;
    }
    let dosya = File::open(yol).ok()?;
    let mut icerik = String::new();
    dosya.take(en_buyuk + 1).read_to_string(&mut icerik).ok()?;
    if icerik.len() as u64 > en_buyuk {
        return None;
    }
    Some(icerik)
}

/// Küçük ayar dosyasını aynı klasörde benzersiz geçici dosya + fsync + rename ile atomik yazar.
pub(crate) fn kucuk_ayar_yaz(yol: &Path, onek: &str, icerik: &str) -> io::Result<()> {
    let Some(klasor) = yol.parent() else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "missing parent directory",
        ));
    };
    fs::create_dir_all(klasor)?;

    let pid = std::process::id();
    let mut gecici_yol = None;
    let mut dosya = None;
    for _ in 0..32 {
        let sira = AYAR_GECICI_SAYAC.fetch_add(1, Ordering::Relaxed);
        let aday = klasor.join(format!(".{onek}.{pid}.{sira}.tmp"));
        match OpenOptions::new().write(true).create_new(true).open(&aday) {
            Ok(f) => {
                gecici_yol = Some(aday);
                dosya = Some(f);
                break;
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }

    let (mut gecici_dosya, gecici) = match (dosya, gecici_yol) {
        (Some(f), Some(p)) => (f, p),
        _ => {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "could not create temp file",
            ))
        }
    };

    let sonuc = (|| -> io::Result<()> {
        gecici_dosya.write_all(icerik.as_bytes())?;
        gecici_dosya.sync_all()?;
        drop(gecici_dosya);
        fs::rename(&gecici, yol)?;
        Ok(())
    })();

    if sonuc.is_err() {
        let _ = fs::remove_file(&gecici);
    }
    sonuc
}

/// Kayıtlı görünüm tercihini yükler; dosya yoksa veya okunamazsa varsayılan döner.
pub fn yukle() -> Gorunum {
    gorunum_yolu()
        .map(|yol| Gorunum::oku(&yol))
        .unwrap_or_default()
}

/// Görünüm tercihini diske yazar.
pub fn kaydet(gorunum: Gorunum, m: &'static Metin) -> Result<(), String> {
    let yol = gorunum_yolu().ok_or_else(|| m.hata_gorunum_yolu.to_owned())?;
    gorunum
        .yaz(&yol)
        .map_err(|e| doldur(m.hata_gorunum_yaz, &[("hata", &e.to_string())]))
}

/// `gorunum_yolu()` ile aynı klasörde `dil.yaml` yolunu döndürür.
pub fn dil_yolu() -> Option<PathBuf> {
    ayar_dosyasi_yolu("dil.yaml")
}

/// `dil.yaml` dosyasından dil tercihini sınırlı boyda okur; yoksa/bozuksa `Sistem`.
pub fn dil_oku(yol: &Path) -> DilSecimi {
    let Some(metin_icerik) = kucuk_ayar_oku(yol, EN_BUYUK_DIL_DOSYASI) else {
        return DilSecimi::Sistem;
    };
    for satir in metin_icerik.lines() {
        let kirpilmis = satir.trim();
        if kirpilmis.is_empty() || kirpilmis.starts_with('#') {
            continue;
        }
        if let Some((anahtar, deger)) = kirpilmis.split_once(':') {
            if anahtar.trim() == "dil" {
                let deger = deger.trim().trim_matches('"').trim_matches('\'');
                return DilSecimi::anahtardan(deger).unwrap_or(DilSecimi::Sistem);
            }
        }
    }
    DilSecimi::Sistem
}

/// `dil.yaml` dosyasını aynı klasörde geçici dosya + fsync + rename ile atomik yazar.
pub fn dil_yaz(yol: &Path, secim: DilSecimi) -> io::Result<()> {
    let icerik = format!("dil: {}\n", secim.anahtar());
    kucuk_ayar_yaz(yol, "dil.yaml", &icerik)
}

/// Kullanıcının kayıtlı dil tercihini yükler.
pub fn dil_yukle() -> DilSecimi {
    dil_yolu().map(|y| dil_oku(&y)).unwrap_or(DilSecimi::Sistem)
}

/// Dil tercihini diske yazar.
pub fn dil_kaydet(secim: DilSecimi, m: &'static Metin) -> Result<(), String> {
    let yol = dil_yolu().ok_or_else(|| m.hata_dil_yolu.to_owned())?;
    dil_yaz(&yol, secim).map_err(|e| doldur(m.hata_dil_yaz, &[("hata", &e.to_string())]))
}

/// Tema tercihini libadwaita `StyleManager`'a uygular.
pub fn tema_uygula(tema: Tema) {
    let renk_semasi = match tema {
        Tema::Sistem => adw::ColorScheme::Default,
        Tema::Acik => adw::ColorScheme::ForceLight,
        Tema::Koyu => adw::ColorScheme::ForceDark,
    };
    adw::StyleManager::default().set_color_scheme(renk_semasi);
}

type GorunumDinleyici = Rc<dyn Fn(Gorunum, DilSecimi)>;

struct GorunumModelIci {
    gorunum: Gorunum,
    dil_secimi: DilSecimi,
    sonraki_id: usize,
    dinleyiciler: Vec<(usize, GorunumDinleyici)>,
}

/// Başlık menüsü ile Ayarlar penceresinin ortak tema/palet/dil durumu.
///
/// Bir yerde yapılan değişiklik tek sefer diske yazılır ve tüm dinleyicilere
/// sonsuz döngü oluşturmadan yansıtılır.
pub struct GorunumModeli {
    ic: RefCell<GorunumModelIci>,
    m: &'static Metin,
    degisti: Rc<dyn Fn(Gorunum)>,
    bildir: Rc<dyn Fn(&str)>,
    bildiriliyor: Cell<bool>,
}

impl GorunumModeli {
    pub fn yeni(
        gorunum: Gorunum,
        dil_secimi: DilSecimi,
        m: &'static Metin,
        degisti: Rc<dyn Fn(Gorunum)>,
        bildir: Rc<dyn Fn(&str)>,
    ) -> Rc<Self> {
        Rc::new(Self {
            ic: RefCell::new(GorunumModelIci {
                gorunum,
                dil_secimi,
                sonraki_id: 1,
                dinleyiciler: Vec::new(),
            }),
            m,
            degisti,
            bildir,
            bildiriliyor: Cell::new(false),
        })
    }

    pub fn gorunum(&self) -> Gorunum {
        self.ic.borrow().gorunum
    }

    pub fn dil_secimi(&self) -> DilSecimi {
        self.ic.borrow().dil_secimi
    }

    pub fn dinleyici_ekle(&self, f: impl Fn(Gorunum, DilSecimi) + 'static) -> usize {
        let mut ic = self.ic.borrow_mut();
        let id = ic.sonraki_id;
        ic.sonraki_id = ic.sonraki_id.wrapping_add(1);
        ic.dinleyiciler.push((id, Rc::new(f)));
        id
    }

    pub fn dinleyici_kaldir(&self, id: usize) {
        if let Ok(mut ic) = self.ic.try_borrow_mut() {
            ic.dinleyiciler.retain(|(mevcut_id, _)| *mevcut_id != id);
        }
    }

    pub fn tema_ayarla(&self, tema: Tema) {
        if self.bildiriliyor.get() {
            return;
        }
        let (yeni_g, dil) = {
            let mut ic = self.ic.borrow_mut();
            if ic.gorunum.tema == tema {
                return;
            }
            ic.gorunum.tema = tema;
            (ic.gorunum, ic.dil_secimi)
        };
        tema_uygula(tema);
        (self.degisti)(yeni_g);
        if let Err(hata) = kaydet(yeni_g, self.m) {
            (self.bildir)(&hata);
        }
        self.dinleyicileri_bildir(yeni_g, dil);
    }

    pub fn palet_ayarla(&self, palet: Palet) {
        if self.bildiriliyor.get() {
            return;
        }
        let (yeni_g, dil) = {
            let mut ic = self.ic.borrow_mut();
            if ic.gorunum.palet == palet {
                return;
            }
            ic.gorunum.palet = palet;
            (ic.gorunum, ic.dil_secimi)
        };
        (self.degisti)(yeni_g);
        if let Err(hata) = kaydet(yeni_g, self.m) {
            (self.bildir)(&hata);
        }
        self.dinleyicileri_bildir(yeni_g, dil);
    }

    pub fn dil_ayarla(&self, secim: DilSecimi) {
        if self.bildiriliyor.get() {
            return;
        }
        let (g, yeni_dil) = {
            let mut ic = self.ic.borrow_mut();
            if ic.dil_secimi == secim {
                return;
            }
            ic.dil_secimi = secim;
            (ic.gorunum, ic.dil_secimi)
        };
        match dil_kaydet(yeni_dil, self.m) {
            Ok(()) => (self.bildir)(self.m.dil_kaydedildi_bildirimi),
            Err(hata) => (self.bildir)(&hata),
        }
        self.dinleyicileri_bildir(g, yeni_dil);
    }

    fn dinleyicileri_bildir(&self, gorunum: Gorunum, dil: DilSecimi) {
        let dinleyiciler: Vec<GorunumDinleyici> = self
            .ic
            .borrow()
            .dinleyiciler
            .iter()
            .map(|(_, f)| f.clone())
            .collect();
        self.bildiriliyor.set(true);
        for f in dinleyiciler {
            f(gorunum, dil);
        }
        self.bildiriliyor.set(false);
    }
}

/// Başlık çubuğundaki görünüm menüsü düğmesini oluşturur (Tema, Palet, Dil, Ayarlar, Sistem raporu ve Yüzen gösterge).
pub fn menu_dugmesi_kur(
    model: Rc<GorunumModeli>,
    etkin_dil: Dil,
    koyu: Rc<Cell<bool>>,
    ayarlar_ac: Rc<dyn Fn()>,
    rapor_ac: Rc<dyn Fn()>,
    mini_ac: Rc<dyn Fn()>,
) -> gtk::MenuButton {
    let m = metin(etkin_dil);
    let baslangic = model.gorunum();
    let baslangic_dil = model.dil_secimi();
    let senkron_icinde = Rc::new(Cell::new(false));

    let icerik = gtk::Box::new(gtk::Orientation::Vertical, 10);
    icerik.set_margin_top(12);
    icerik.set_margin_bottom(12);
    icerik.set_margin_start(12);
    icerik.set_margin_end(12);
    icerik.set_width_request(240);

    // --- Tema bölümü ---
    let tema_baslik = gtk::Label::new(None);
    tema_baslik.set_text(m.menu_tema);
    tema_baslik.set_xalign(0.0);
    tema_baslik.add_css_class("kart-baslik");
    icerik.append(&tema_baslik);

    let tema_kutu = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    tema_kutu.add_css_class("linked");
    tema_kutu.set_homogeneous(true);

    let temalar = [
        (Tema::Sistem, m.tema_sistem),
        (Tema::Acik, m.tema_acik),
        (Tema::Koyu, m.tema_koyu),
    ];
    let mut ilk_tema_dugme: Option<gtk::ToggleButton> = None;
    let mut tema_dugmeleri: Vec<(Tema, gtk::ToggleButton)> = Vec::new();
    for (tema, ad) in temalar {
        let dugme = gtk::ToggleButton::with_label(ad);
        if let Some(ref grup) = ilk_tema_dugme {
            dugme.set_group(Some(grup));
        } else {
            ilk_tema_dugme = Some(dugme.clone());
        }
        dugme.set_active(baslangic.tema == tema);

        let model_k = model.clone();
        let senk = senkron_icinde.clone();
        dugme.connect_toggled(move |d| {
            if !d.is_active() || senk.get() {
                return;
            }
            model_k.tema_ayarla(tema);
        });
        tema_dugmeleri.push((tema, dugme.clone()));
        tema_kutu.append(&dugme);
    }
    icerik.append(&tema_kutu);

    icerik.append(&gtk::Separator::new(gtk::Orientation::Horizontal));

    // --- Grafik paleti bölümü ---
    let palet_baslik = gtk::Label::new(None);
    palet_baslik.set_text(m.menu_palet);
    palet_baslik.set_xalign(0.0);
    palet_baslik.add_css_class("kart-baslik");
    icerik.append(&palet_baslik);

    let paletler = [
        (Palet::Ubuntu, m.palet_ubuntu),
        (Palet::Okyanus, m.palet_okyanus),
        (Palet::Orman, m.palet_orman),
        (Palet::Neon, m.palet_neon),
        (Palet::RenkKoru, m.palet_renk_koru),
    ];
    let palet_kutu = gtk::Box::new(gtk::Orientation::Vertical, 4);
    let mut ilk_palet_dugme: Option<gtk::CheckButton> = None;
    let mut palet_dugmeleri: Vec<(Palet, gtk::CheckButton)> = Vec::new();
    let mut ornek_alanlari: Vec<gtk::DrawingArea> = Vec::new();

    for (palet, ad) in paletler {
        let satir = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        satir.set_valign(gtk::Align::Center);

        let secim = gtk::CheckButton::with_label(ad);
        if let Some(ref grup) = ilk_palet_dugme {
            secim.set_group(Some(grup));
        } else {
            ilk_palet_dugme = Some(secim.clone());
        }
        secim.set_active(baslangic.palet == palet);
        secim.set_hexpand(true);

        // 3 küçük renk örneği dairesi
        let ornek = gtk::DrawingArea::new();
        ornek.set_content_width(44);
        ornek.set_content_height(16);
        ornek.set_valign(gtk::Align::Center);
        {
            let koyu_k = koyu.clone();
            ornek.set_draw_func(move |_area, cr, _w, h| {
                let renkler = RenkPaleti::ornek_renkler(palet, koyu_k.get());
                let y = h as f64 / 2.0;
                for (i, r) in renkler.iter().enumerate() {
                    let x = 7.0 + i as f64 * 14.0;
                    cr.arc(x, y, 5.0, 0.0, std::f64::consts::TAU);
                    cr.set_source_rgba(r.r, r.g, r.b, r.a);
                    let _ = cr.fill();
                }
            });
        }
        ornek_alanlari.push(ornek.clone());

        let model_k = model.clone();
        let senk = senkron_icinde.clone();
        secim.connect_toggled(move |d| {
            if !d.is_active() || senk.get() {
                return;
            }
            model_k.palet_ayarla(palet);
        });
        palet_dugmeleri.push((palet, secim.clone()));

        satir.append(&secim);
        satir.append(&ornek);
        palet_kutu.append(&satir);
    }
    icerik.append(&palet_kutu);

    icerik.append(&gtk::Separator::new(gtk::Orientation::Horizontal));

    // --- Dil bölümü ---
    let dil_baslik = gtk::Label::new(None);
    dil_baslik.set_text(m.menu_dil);
    dil_baslik.set_xalign(0.0);
    dil_baslik.add_css_class("kart-baslik");
    icerik.append(&dil_baslik);

    let dil_kutu = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    dil_kutu.add_css_class("linked");
    dil_kutu.set_homogeneous(true);

    let diller = [
        (DilSecimi::Sistem, m.dil_sistem),
        (DilSecimi::Tr, m.dil_tr),
        (DilSecimi::En, m.dil_en),
    ];
    let mut ilk_dil_dugme: Option<gtk::ToggleButton> = None;
    let mut dil_dugmeleri: Vec<(DilSecimi, gtk::ToggleButton)> = Vec::new();
    for (dil_secimi, ad) in diller {
        let dugme = gtk::ToggleButton::with_label(ad);
        if let Some(ref grup) = ilk_dil_dugme {
            dugme.set_group(Some(grup));
        } else {
            ilk_dil_dugme = Some(dugme.clone());
        }
        dugme.set_active(baslangic_dil == dil_secimi);

        let model_k = model.clone();
        let senk = senkron_icinde.clone();
        dugme.connect_toggled(move |d| {
            if !d.is_active() || senk.get() {
                return;
            }
            model_k.dil_ayarla(dil_secimi);
        });
        dil_dugmeleri.push((dil_secimi, dugme.clone()));
        dil_kutu.append(&dugme);
    }
    icerik.append(&dil_kutu);

    let dil_not = gtk::Label::new(None);
    dil_not.set_text(m.dil_yeniden_ac_notu);
    dil_not.set_xalign(0.0);
    dil_not.set_wrap(true);
    dil_not.set_max_width_chars(30);
    dil_not.add_css_class("soluk-yazi");
    icerik.append(&dil_not);

    icerik.append(&gtk::Separator::new(gtk::Orientation::Horizontal));

    let ayarlar_dugme = gtk::Button::with_label(m.menu_ayarlar);
    ayarlar_dugme.add_css_class("flat");
    icerik.append(&ayarlar_dugme);

    let rapor_dugme = gtk::Button::with_label(m.menu_sistem_raporu);
    rapor_dugme.add_css_class("flat");
    icerik.append(&rapor_dugme);

    let mini_dugme = gtk::Button::with_label(m.menu_yuzen_gosterge);
    mini_dugme.add_css_class("flat");
    icerik.append(&mini_dugme);

    // Ayarlar penceresindeki görünüm/dil değişikliklerini menüye zayıf başvuruyla döngüsüz yansıt.
    {
        let senk = senkron_icinde;
        let tema_zayif: Vec<(Tema, gtk::glib::WeakRef<gtk::ToggleButton>)> = tema_dugmeleri
            .into_iter()
            .map(|(t, d)| (t, d.downgrade()))
            .collect();
        let palet_zayif: Vec<(Palet, gtk::glib::WeakRef<gtk::CheckButton>)> = palet_dugmeleri
            .into_iter()
            .map(|(p, d)| (p, d.downgrade()))
            .collect();
        let dil_zayif: Vec<(DilSecimi, gtk::glib::WeakRef<gtk::ToggleButton>)> = dil_dugmeleri
            .into_iter()
            .map(|(s, d)| (s, d.downgrade()))
            .collect();
        model.dinleyici_ekle(move |g, d| {
            senk.set(true);
            for (t, zayif) in &tema_zayif {
                if *t == g.tema {
                    if let Some(dugme) = zayif.upgrade() {
                        if !dugme.is_active() {
                            dugme.set_active(true);
                        }
                    }
                }
            }
            for (p, zayif) in &palet_zayif {
                if *p == g.palet {
                    if let Some(dugme) = zayif.upgrade() {
                        if !dugme.is_active() {
                            dugme.set_active(true);
                        }
                    }
                }
            }
            for (sec, zayif) in &dil_zayif {
                if *sec == d {
                    if let Some(dugme) = zayif.upgrade() {
                        if !dugme.is_active() {
                            dugme.set_active(true);
                        }
                    }
                }
            }
            senk.set(false);
        });
    }

    let popover = gtk::Popover::new();
    popover.set_child(Some(&icerik));
    {
        let p = popover.downgrade();
        ayarlar_dugme.connect_clicked(move |_| {
            if let Some(pop) = p.upgrade() {
                pop.popdown();
            }
            ayarlar_ac();
        });
    }
    {
        let p = popover.downgrade();
        rapor_dugme.connect_clicked(move |_| {
            if let Some(pop) = p.upgrade() {
                pop.popdown();
            }
            rapor_ac();
        });
    }
    {
        let p = popover.downgrade();
        mini_dugme.connect_clicked(move |_| {
            if let Some(pop) = p.upgrade() {
                pop.popdown();
            }
            mini_ac();
        });
    }
    {
        let alanlar: Vec<gtk::glib::WeakRef<gtk::DrawingArea>> = ornek_alanlari
            .into_iter()
            .map(|a| a.downgrade())
            .collect();
        popover.connect_show(move |_| {
            for zayif in &alanlar {
                if let Some(alan) = zayif.upgrade() {
                    alan.queue_draw();
                }
            }
        });
    }

    gtk::MenuButton::builder()
        .icon_name("open-menu-symbolic")
        .tooltip_text(m.menu_gorunum_ipucu)
        .popover(&popover)
        .build()
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn dil_yaml_yazilir_okunur_bozuk_sisteme_duser() {
        let sira = AYAR_GECICI_SAYAC.fetch_add(1, Ordering::Relaxed);
        let klasor = std::env::temp_dir().join(format!(
            "sp-dil-{}-{sira}",
            std::process::id()
        ));
        let yol = klasor.join("dil.yaml");

        assert_eq!(dil_oku(&yol), DilSecimi::Sistem);

        dil_yaz(&yol, DilSecimi::En).unwrap();
        assert_eq!(dil_oku(&yol), DilSecimi::En);

        dil_yaz(&yol, DilSecimi::Tr).unwrap();
        assert_eq!(dil_oku(&yol), DilSecimi::Tr);

        fs::write(&yol, "dil: fr\n").unwrap();
        assert_eq!(dil_oku(&yol), DilSecimi::Sistem);

        let _ = fs::remove_dir_all(&klasor);
    }
}
