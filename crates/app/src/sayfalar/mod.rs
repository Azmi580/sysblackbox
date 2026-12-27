//! Sayfa arayüzü (`Sayfa` trait'i), tek kayıt listesi ve ortak arayüz yardımcıları.
//!
//! Yeni bir sayfa eklemek için bir modül dosyası eklemek ve `KAYITLAR` listesine
//! tek satır koymak yeterlidir; ana pencere ve kenar çubuğu sayfaları tek tek tanımaz.

pub mod ag;
pub mod baslangic;
pub mod bellek;
pub mod cpu;
pub mod disk;
pub mod gecmis;
pub mod gpu;
pub mod islemler;
pub mod konteyner;
pub mod oyun;
pub mod ozet;
pub mod pil;
pub mod robotik;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk::pango;
use gtk::prelude::*;

use ortak::ayar::Ayar;
use ortak::gorunum::Palet;
use ortak::metin::{metin, Dil, Metin};
use ortak::olcum::{AjanSatiri, Olcum, TamSatir};

use crate::gecmis::Gecmis;
use crate::renk::{durum_sinifi_uygula, Durum};
use crate::teshis_durum::TeshisTamponu;
use crate::veri::DemoKipi;

/// Kenar çubuğundaki sayfa grupları (`docs/architecture.md` bölüm 28).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SayfaGrubu {
    Genel,
    Donanim,
    Programlar,
    Ozel,
}

impl SayfaGrubu {
    pub const TUMU: [SayfaGrubu; 4] = [
        SayfaGrubu::Genel,
        SayfaGrubu::Donanim,
        SayfaGrubu::Programlar,
        SayfaGrubu::Ozel,
    ];

    pub fn baslik(self, m: &'static Metin) -> &'static str {
        match self {
            SayfaGrubu::Genel => m.grup_genel,
            SayfaGrubu::Donanim => m.grup_donanim,
            SayfaGrubu::Programlar => m.grup_programlar,
            SayfaGrubu::Ozel => m.grup_ozel,
        }
    }
}

/// Kenar çubuğu satırının sağındaki görsel: canlı mini grafik ya da simge.
pub enum KenarGorsel {
    MiniGrafik(gtk::DrawingArea),
    Simge(&'static str),
}

/// Kenar çubuğu satırında gösterilecek anlık özet metni ve isteğe bağlı eşik durumu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KenarOzet {
    pub metin: String,
    pub durum: Option<Durum>,
}

/// Grafik çizim fonksiyonlarının paylaştığı salt-okunur durum erişimi.
#[derive(Clone)]
pub struct CizimBaglami {
    pub gecmis: Rc<RefCell<Gecmis>>,
    pub koyu: Rc<Cell<bool>>,
    pub palet: Rc<Cell<Palet>>,
    pub dil: Dil,
}

/// Sayfa kurucularına verilen ortak bağlam.
pub struct SayfaBaglami<'a> {
    pub pencere: &'a adw::ApplicationWindow,
    pub cizim: CizimBaglami,
    pub teshis_tamponu: Rc<RefCell<TeshisTamponu>>,
    pub ayar: &'a Ayar,
    pub dil: Dil,
    pub demo: bool,
    pub demo_kipi: DemoKipi,
    pub bildir: Rc<dyn Fn(&str)>,
    pub git: Rc<dyn Fn(&str)>,
}

/// Bütün sayfaların uyguladığı ortak arayüz.
pub trait Sayfa {
    fn kimlik(&self) -> &'static str;
    fn baslik(&self) -> &'static str;
    fn grup(&self) -> SayfaGrubu;

    /// Ölçüme göre sayfanın bu makinede kullanılabilir olup olmadığını bildirir.
    /// Ölçüm henüz gelmediyse (`None`) veya bağlantı koptuğunda `true` dönerek titremeyi önler.
    fn kullanilabilir(&self, _son_olcum: Option<&Olcum>) -> bool {
        true
    }

    /// Tam ajan satırına (ağ/fan dahil) göre kullanılabilirlik; varsayılan `kullanilabilir`'e yönlenir.
    fn kullanilabilir_satirdan(&self, son_satir: Option<&AjanSatiri>) -> bool {
        self.kullanilabilir(son_satir.map(|s| &s.ajan.olcum))
    }

    /// Kart eklerini de içeren tam satıra göre kullanılabilirlik; varsayılan `kullanilabilir_satirdan`'a yönlenir.
    fn kullanilabilir_tam_satirdan(&self, son_satir: Option<&TamSatir>) -> bool {
        self.kullanilabilir_satirdan(son_satir.map(|s| &s.satir))
    }

    /// `--sayfa <kimlik>` ile doğrudan açılışta sayfanın seçilip seçilemeyeceğini bildirir.
    /// Arka plan taraması geç tamamlanan sayfalar (ör. Konteynerler) bunu `true` döndürebilir.
    fn baslangicta_acilabilir(&self) -> bool {
        self.kullanilabilir_satirdan(None)
    }

    fn kok(&self) -> gtk::Widget;
    fn kenar_gorseli(&self) -> KenarGorsel;

    /// Henüz ölçüm gelmemişken kenar satırında görünecek başlangıç metni.
    fn baslangic_ozeti(&self) -> &'static str {
        "—"
    }

    /// Bağlantı koptuğunda kenar özetinin sıfırlanıp sıfırlanmayacağını bildirir.
    fn olcum_bagimli(&self) -> bool {
        true
    }

    /// Gelen ölçümden kenar çubuğu özetini üretir (ölçüm tabanlı sayfalar için).
    fn kenar_ozeti(&self, _olcum: &Olcum, _ayar: &Ayar) -> Option<KenarOzet> {
        None
    }

    /// Tam ajan satırından kenar özeti; varsayılan `kenar_ozeti`'ne yönlenir.
    fn kenar_ozeti_satirdan(&self, satir: &AjanSatiri, ayar: &Ayar) -> Option<KenarOzet> {
        self.kenar_ozeti(&satir.ajan.olcum, ayar)
    }

    /// Kart eklerini de içeren tam satırdan kenar özeti; varsayılan `kenar_ozeti_satirdan`'a yönlenir.
    fn kenar_ozeti_tam_satirdan(&self, satir: &TamSatir, ayar: &Ayar) -> Option<KenarOzet> {
        self.kenar_ozeti_satirdan(&satir.satir, ayar)
    }

    /// Sayfa görünür olduğunda çağrılır (ör. sayfaya özel arka plan işini başlatır).
    fn goster(&mut self) {}

    /// Sayfa gizlendiğinde çağrılır (ör. sayfaya özel arka plan işini durdurur).
    fn gizle(&mut self) {}

    /// Yeni ölçüm geldiğinde yalnız görünür sayfa için çağrılır.
    fn guncelle(&mut self, _olcum: &Olcum, _ayar: &Ayar) {}

    /// Yeni ajan satırı geldiğinde yalnız görünür sayfa için çağrılır; varsayılan `guncelle`'ye yönlenir.
    fn guncelle_satirdan(&mut self, satir: &AjanSatiri, ayar: &Ayar) {
        self.guncelle(&satir.ajan.olcum, ayar);
    }

    /// Kart eklerini de içeren tam satır geldiğinde yalnız görünür sayfa için çağrılır.
    fn guncelle_tam_satirdan(&mut self, satir: &TamSatir, ayar: &Ayar) {
        self.guncelle_satirdan(&satir.satir, ayar);
    }

    /// Tema/palet değişiminde veya gerektiğinde grafikleri yeniden çizer.
    fn ciz(&self) {}

    /// Bağlantı koptuğunda canlı değerleri temizler.
    fn temizle(&mut self) {}

    /// Sayfaya özel arka plan kanallarını ana döngüde tüketir; gerekirse kenar özeti döner.
    fn periyodik_isle(&mut self) -> Option<KenarOzet> {
        None
    }

    /// Pencere kapanırken sayfaya özel iş parçacıklarını durdurur.
    fn kapat(&mut self) {}
}

type SayfaKurucu = fn(&SayfaBaglami<'_>) -> Box<dyn Sayfa>;

/// Uygulamanın bütün sayfalarının tek kayıt listesi.
const KAYITLAR: &[(&str, SayfaKurucu)] = &[
    ("ozet", |b| {
        Box::new(ozet::OzetSayfasi::yeni(
            b.cizim.clone(),
            b.ayar,
            b.teshis_tamponu.clone(),
            b.demo_kipi,
            b.git.clone(),
        ))
    }),
    ("gecmis", |b| {
        Box::new(gecmis::GecmisSayfasi::yeni(
            b.pencere,
            b.cizim.clone(),
            b.ayar,
            b.demo_kipi,
            b.bildir.clone(),
            b.git.clone(),
        ))
    }),
    ("cpu", |b| {
        Box::new(cpu::CpuSayfasi::yeni(b.cizim.clone(), b.ayar))
    }),
    ("gpu", |b| {
        Box::new(gpu::GpuSayfasi::yeni(b.cizim.clone(), b.ayar))
    }),
    ("bellek", |b| {
        Box::new(bellek::BellekSayfasi::yeni(b.cizim.clone(), b.ayar))
    }),
    ("disk", |b| {
        Box::new(disk::DiskSayfasi::yeni(b.cizim.clone(), b.ayar, b.demo_kipi))
    }),
    ("ag", |b| {
        Box::new(ag::AgSayfasi::yeni(b.cizim.clone(), b.ayar))
    }),
    ("pil", |b| {
        Box::new(pil::PilSayfasi::yeni(b.cizim.clone(), b.demo))
    }),
    ("islemler", |b| {
        Box::new(islemler::IslemlerSayfasi::yeni(
            b.pencere,
            b.dil,
            b.demo,
            b.bildir.clone(),
        ))
    }),
    ("baslangic", |b| {
        Box::new(baslangic::BaslangicSayfasi::yeni(
            b.dil,
            b.demo,
            b.bildir.clone(),
        ))
    }),
    ("konteyner", |b| {
        Box::new(konteyner::KonteynerSayfasi::yeni(
            b.cizim.clone(),
            b.ayar,
            b.demo,
            b.bildir.clone(),
        ))
    }),
    ("robotik", |b| {
        Box::new(robotik::RobotikSayfasi::yeni(
            b.pencere,
            b.cizim.clone(),
            b.ayar,
            b.demo,
            b.bildir.clone(),
        ))
    }),
    ("oyun", |b| {
        Box::new(oyun::OyunSayfasi::yeni(
            b.pencere,
            b.cizim.clone(),
            b.ayar,
            b.demo_kipi,
            b.bildir.clone(),
        ))
    }),
];

/// Kayıt listesindeki bütün sayfaları sırayla kurar.
pub fn sayfalari_kur(baglam: &SayfaBaglami<'_>) -> Vec<Box<dyn Sayfa>> {
    KAYITLAR.iter().map(|(_, kur)| kur(baglam)).collect()
}

/// En az bir görünür sayfası olan grupları standart sırada döndürür.
pub fn gorunur_gruplar(sayfa_durumlari: &[(SayfaGrubu, bool)]) -> Vec<SayfaGrubu> {
    SayfaGrubu::TUMU
        .iter()
        .copied()
        .filter(|g| {
            sayfa_durumlari
                .iter()
                .any(|&(sg, gorunur)| sg == *g && gorunur)
        })
        .collect()
}

/// Sayfa içeriğini `adw::Clamp` + `gtk::ScrolledWindow` içine sarar.
pub fn sayfa_sarici(icerik: &gtk::Box) -> gtk::ScrolledWindow {
    icerik.set_margin_top(16);
    icerik.set_margin_bottom(24);
    icerik.set_margin_start(16);
    icerik.set_margin_end(16);

    let clamp = adw::Clamp::builder()
        .maximum_size(1080)
        .tightening_threshold(720)
        .child(icerik)
        .build();

    gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vexpand(true)
        .hexpand(true)
        .child(&clamp)
        .build()
}

/// Standart kenarlıklı kart kutusu oluşturur.
pub fn kart_kutusu(baslik: Option<&str>) -> gtk::Box {
    let kutu = gtk::Box::new(gtk::Orientation::Vertical, 10);
    kutu.add_css_class("panel-kart");
    if let Some(metin) = baslik {
        let etiket = gtk::Label::new(None);
        etiket.set_text(metin);
        etiket.set_xalign(0.0);
        etiket.add_css_class("kart-baslik");
        kutu.append(&etiket);
    }
    kutu
}

/// Düz metin kullanan anahtar-değer satırı.
///
/// Sistemden gelen metinler her zaman `set_text` ile yazılır; Pango markup yorumlanmaz.
pub struct AnahtarDegerSatir {
    pub kutu: gtk::Box,
    ad: gtk::Label,
    pub deger: gtk::Label,
}

impl AnahtarDegerSatir {
    pub fn yeni(anahtar: &str) -> Self {
        let kutu = gtk::Box::new(gtk::Orientation::Horizontal, 12);

        let ad = gtk::Label::new(None);
        ad.set_text(anahtar);
        ad.set_xalign(0.0);
        ad.set_hexpand(true);
        ad.add_css_class("soluk-yazi");

        let deger = gtk::Label::new(None);
        deger.set_text("—");
        deger.set_xalign(1.0);
        deger.set_ellipsize(pango::EllipsizeMode::End);
        deger.add_css_class("sayisal");

        kutu.append(&ad);
        kutu.append(&deger);

        Self { kutu, ad, deger }
    }

    pub fn anahtar_ayarla(&self, metin: &str) {
        self.ad.set_text(metin);
    }

    pub fn ayarla(&self, metin: &str) {
        self.deger.set_text(metin);
        self.kutu.set_visible(true);
    }

    pub fn gizle(&self) {
        self.kutu.set_visible(false);
    }
}

/// Eşik durumunu hem renk hem metinle gösteren rozet.
pub struct DurumRozet {
    pub etiket: gtk::Label,
    metinler: &'static Metin,
}

impl DurumRozet {
    pub fn yeni(dil: Dil) -> Self {
        let m = metin(dil);
        let etiket = gtk::Label::new(None);
        etiket.set_text(Durum::Normal.yazi(m));
        etiket.add_css_class("durum-rozet");
        durum_sinifi_uygula(&etiket, Durum::Normal);
        Self {
            etiket,
            metinler: m,
        }
    }

    pub fn guncelle(&self, durum: Durum) {
        self.etiket.set_text(durum.yazi(self.metinler));
        durum_sinifi_uygula(&self.etiket, durum);
    }
}

/// Üstte küçük başlık, altta orta boy değer gösteren özet metrik bloğu.
pub struct MetrikBlok {
    pub kutu: gtk::Box,
    baslik: gtk::Label,
    pub deger: gtk::Label,
}

impl MetrikBlok {
    pub fn yeni(baslik: &str) -> Self {
        let kutu = gtk::Box::new(gtk::Orientation::Vertical, 2);

        let ust = gtk::Label::new(None);
        ust.set_text(baslik);
        ust.set_xalign(0.0);
        ust.add_css_class("soluk-yazi");

        let deger = gtk::Label::new(None);
        deger.set_text("—");
        deger.set_xalign(0.0);
        deger.add_css_class("orta-deger");

        kutu.append(&ust);
        kutu.append(&deger);

        Self {
            kutu,
            baslik: ust,
            deger,
        }
    }

    pub fn baslik_ayarla(&self, metin: &str) {
        self.baslik.set_text(metin);
    }
}

/// FlowBox içindeki bir öğeyi sarmalayan `FlowBoxChild` ile birlikte gizler/gösterir.
pub fn flow_oge_gorunurlugu(widget: &impl gtk::prelude::WidgetExt, gorunur: bool) {
    widget.set_visible(gorunur);
    if let Some(ebeveyn) = widget.parent() {
        ebeveyn.set_visible(gorunur);
    }
}

#[cfg(test)]
mod testler {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn kayit_listesinde_kimlikler_benzersiz() {
        let mut gorulen = HashSet::new();
        assert!(!KAYITLAR.is_empty());
        for &(kimlik, _) in KAYITLAR {
            assert!(!kimlik.is_empty());
            assert!(
                gorulen.insert(kimlik),
                "yinelenen sayfa kimliği: {kimlik}"
            );
        }
    }

    #[test]
    fn bos_veya_tum_satirlari_gizli_gruplar_gizlenir() {
        let durumlar = [
            (SayfaGrubu::Donanim, true),
            (SayfaGrubu::Donanim, false),
            (SayfaGrubu::Programlar, false),
            (SayfaGrubu::Ozel, true),
        ];
        assert_eq!(
            gorunur_gruplar(&durumlar),
            vec![SayfaGrubu::Donanim, SayfaGrubu::Ozel]
        );
        assert!(gorunur_gruplar(&[]).is_empty());
        assert!(gorunur_gruplar(&[(SayfaGrubu::Genel, false)]).is_empty());
    }
}
