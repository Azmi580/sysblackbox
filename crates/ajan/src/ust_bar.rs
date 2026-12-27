//! Üst bardaki işlemci ve ekran kartı ögeleri, yazıları ve menüleri (StatusNotifierItem + dbusmenu).
//!
//! Ubuntu eklentisi yazıyı hep tema renginde gösterir; bu yüzden renk simgede taşınır.
//! Pencere kurulu değilse menüde "Paneli aç" yerine anlık değerler durur.
//! D-Bus işleri kendi iş parçacığındadır; masaüstü yanıt vermezse ölçüm döngüsü beklemez.

use crate::ham::sistem;
use crate::simge::{self, Cihaz};
use crate::pencere::Panel;
use crate::{bildirim, otomatik};
use ksni::blocking::{Handle, TrayMethods};
use ksni::menu::{CheckmarkItem, StandardItem};
use ksni::{Category, Icon, MenuItem, OfflineReason, Tray};
use ortak::ayar::{self, Ayar, TeshisAyari};
use ortak::kayit::Kayit as Olcumler;
use ortak::metin::{doldur, metin, Metin};
use ortak::olcum::Olcum;
use ortak::teshis::teshis;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// D-Bus yoksa ya da bağlantı koptuysa yeniden deneme aralığı.
const YENIDEN_DENEME: Duration = Duration::from_secs(5);
/// Son kaydolan öge solda durur. İşlemci hep solda kalsın diye ekran kartından bu kadar sonra kaydolur.
const SIRA_ARASI: Duration = Duration::from_secs(1);
const UYARI_RENGI: [u8; 3] = [0xFF, 0xB0, 0x20];
const KRITIK_RENGI: [u8; 3] = [0xFF, 0x4D, 0x4D];

/// Biçimi doldurur; bilinmeyen değer "–" olur.
fn yazi(bicim: &str, o: &Olcum, gpu: usize) -> String {
    let sayi = |d: Option<f32>| d.map_or_else(|| "–".to_owned(), |d| format!("{d:.0}"));
    let gpu = o.gpular.get(gpu);
    bicim
        .replace("{cpu}", &sayi(cpu_kullanimi(o)))
        .replace("{cpu_sicaklik}", &sayi(o.cpu.sicaklik_c))
        .replace("{gpu}", &sayi(gpu.and_then(|g| g.kullanim_yuzde).map(|d| d as f32)))
        .replace("{gpu_sicaklik}", &sayi(gpu.and_then(|g| g.sicaklik_c).map(|d| d as f32)))
        .replace("{ram}", &sayi(ram_yuzdesi(o)))
}

fn cpu_kullanimi(o: &Olcum) -> Option<f32> {
    (!o.cpu.cekirdekler.is_empty()).then_some(o.cpu.kullanim_yuzde)
}

fn ram_yuzdesi(o: &Olcum) -> Option<f32> {
    (o.bellek.toplam > 0).then(|| o.bellek.kullanilan as f32 * 100.0 / o.bellek.toplam as f32)
}

fn renk_sec(sicaklik: Option<f32>, normal: [u8; 3], uyari: u64, kritik: u64) -> [u8; 3] {
    match sicaklik {
        Some(c) if c >= kritik as f32 => KRITIK_RENGI,
        Some(c) if c >= uyari as f32 => UYARI_RENGI,
        _ => normal,
    }
}

/// Bir ögenin o anki görünümü.
#[derive(Debug, Clone, PartialEq)]
struct Gosterge {
    yazi: String,
    /// Ekran okuyucunun söylediği metin.
    aciklama: String,
    renk: [u8; 3],
    doluluk: u8,
}

impl Gosterge {
    fn yeni(m: &Metin, ad: &str, yazi: String, kullanim: Option<f32>, sicaklik: Option<f32>, renk: [u8; 3]) -> Self {
        let deger = |d: Option<f32>, var: &str, yok: &str| {
            d.map_or_else(|| yok.to_owned(), |d| doldur(var, &[("deger", &format!("{d:.0}"))]))
        };
        let aciklama = format!(
            "{ad}: {}, {}",
            deger(kullanim, m.ajan_kullanim, m.ajan_kullanim_yok),
            deger(sicaklik, m.ajan_sicaklik, m.ajan_sicaklik_yok)
        );
        Gosterge { yazi, aciklama, renk, doluluk: simge::basamak(kullanim) }
    }

    fn cpu(m: &Metin, a: &Ayar, o: &Olcum, gpu: usize) -> Self {
        let c = o.cpu.sicaklik_c;
        let renk = renk_sec(c, a.cpu_rengi, a.cpu_sicaklik_uyari_c, a.cpu_sicaklik_kritik_c);
        Self::yeni(m, m.sayfa_cpu, yazi(&a.cpu_bicimi, o, gpu), cpu_kullanimi(o), c, renk)
    }

    /// `no`: gösterilen kartın `Olcum::gpular` içindeki sırası.
    fn gpu(m: &Metin, a: &Ayar, o: &Olcum, no: usize) -> Self {
        let g = o.gpular.get(no);
        let c = g.and_then(|g| g.sicaklik_c).map(|c| c as f32);
        let renk = renk_sec(c, a.gpu_rengi, a.gpu_sicaklik_uyari_c, a.gpu_sicaklik_kritik_c);
        let kullanim = g.and_then(|g| g.kullanim_yuzde).map(|k| k as f32);
        Self::yeni(m, m.sayfa_gpu, yazi(&a.gpu_bicimi, o, no), kullanim, c, renk)
    }
}

/// Pencere yokken menüde duran tıklanmayan satırlar; pencere varsa boştur.
#[derive(Debug, Clone, Default, PartialEq)]
struct Degerler {
    satirlar: Vec<String>,
    /// Şu anki en önemli yavaşlık nedeni.
    teshis: Option<String>,
}

struct Oge {
    metin: &'static Metin,
    cihaz: Cihaz,
    gosterge: Gosterge,
    /// Çizilmiş simge; yalnız renk ya da doluluk değişince yenilenir.
    simge: Vec<Icon>,
    degerler: Degerler,
    ajan: PathBuf,
    panel: Panel,
    panel_var: bool,
    otomatik_dosya: Option<PathBuf>,
    otomatik_acik: bool,
    /// Üst bar yeniden başlayıp öge yeniden kaydolunca işaretlenir.
    yeniden_kaydoldu: Arc<AtomicBool>,
}

impl Oge {
    fn goster(&mut self, g: Gosterge, d: Degerler) {
        if (g.renk, g.doluluk) != (self.gosterge.renk, self.gosterge.doluluk) {
            self.simge = simge::ciz(self.cihaz, g.renk, g.doluluk);
        }
        self.gosterge = g;
        self.degerler = d;
        self.panel_var = self.panel.var_mi();
    }

    fn paneli_ac(&mut self) {
        if !self.panel.var_mi() {
            return;
        }
        if let Err(h) = self.panel.ac() {
            eprintln!("panel açılamadı: {h}");
        }
    }

    /// "Paneli aç" ya da pencere yoksa anlık değerler.
    fn ust_ogeler(&self) -> Vec<MenuItem<Self>> {
        if self.panel_var {
            let (label, activate) = (self.metin.ajan_paneli_ac.into(), Box::new(Self::paneli_ac));
            return vec![StandardItem { label, activate, ..Default::default() }.into()];
        }
        let satir = |metin: &str, visible| {
            // Menüde tek `_` kısayol harfi demektir ve görünmez.
            StandardItem { label: metin.replace('_', "__"), enabled: false, visible, ..Default::default() }.into()
        };
        let mut ogeler: Vec<MenuItem<Self>> = self.degerler.satirlar.iter().map(|s| satir(s, true)).collect();
        // Neden yokken gizlenir, çıkarılmaz: öge sayısı değişince masaüstü açık menüyü baştan kurar.
        ogeler.push(satir(self.degerler.teshis.as_deref().unwrap_or(""), self.degerler.teshis.is_some()));
        ogeler
    }

    fn otomatigi_oku(&mut self) {
        self.otomatik_acik = self.otomatik_dosya.as_deref().is_some_and(otomatik::acik_mi);
    }

    fn otomatigi_degistir(&mut self) {
        let Some(dosya) = &self.otomatik_dosya else { return };
        if let Err(h) = otomatik::ayarla(dosya, &self.ajan, !otomatik::acik_mi(dosya)) {
            eprintln!("otomatik başlama değiştirilemedi: {h}");
        }
        self.otomatigi_oku();
    }
}

impl Tray for Oge {
    fn id(&self) -> String {
        match self.cihaz {
            Cihaz::Islemci => "sysblackbox-cpu".into(),
            Cihaz::EkranKarti => "sysblackbox-gpu".into(),
        }
    }

    fn title(&self) -> String {
        let ad = match self.cihaz {
            Cihaz::Islemci => self.metin.sayfa_cpu,
            Cihaz::EkranKarti => self.metin.sayfa_gpu,
        };
        format!("{}: {ad}", self.metin.uygulama_adi)
    }

    fn category(&self) -> Category {
        Category::Hardware
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        self.simge.clone()
    }

    fn icon_accessible_desc(&self) -> String {
        self.gosterge.aciklama.clone()
    }

    fn x_ayatana_label(&self) -> String {
        self.gosterge.yazi.clone()
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        self.paneli_ac();
    }

    fn menu_about_to_show(&mut self) {
        // Dosya öbür ögeden ya da dışarıdan değiştirilmiş olabilir.
        self.otomatigi_oku();
        self.panel_var = self.panel.var_mi();
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let mut ogeler = self.ust_ogeler();
        ogeler.extend([
            MenuItem::Separator,
            CheckmarkItem {
                label: self.metin.ajan_oturumda_baslat.into(),
                enabled: self.otomatik_dosya.is_some(),
                checked: self.otomatik_acik,
                activate: Box::new(Self::otomatigi_degistir),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: self.metin.ajan_cikis.into(),
                activate: Box::new(|_| sistem::kapanma_iste()),
                ..Default::default()
            }
            .into(),
        ]);
        ogeler
    }

    fn watcher_online(&self) {
        self.yeniden_kaydoldu.store(true, Ordering::SeqCst);
    }

    /// GNOME Shell yeniden başlarken izleyici kısa süre kaybolur; öge açık kalıp yeniden kaydolur.
    fn watcher_offline(&self, _neden: OfflineReason) -> bool {
        true
    }
}

#[derive(Clone, PartialEq)]
struct Gorunum {
    cpu: Gosterge,
    gpu: Option<Gosterge>,
    degerler: Degerler,
}

pub struct UstBar {
    metin: &'static Metin,
    kanal: Sender<Gorunum>,
    son: Option<Gorunum>,
    gpu_goruldu: bool,
    panel: Panel,
    /// Teşhisin baktığı son kayıtlar; pencere varsa boştur.
    kayitlar: Vec<Olcumler>,
    teshis: Option<String>,
}

impl UstBar {
    pub fn baslat(ajan: PathBuf) -> std::io::Result<Self> {
        // Dil değişirse ajanın yeniden başlaması gerekir.
        let metin = metin(ayar::dil_secimi().coz());
        let (kanal, al) = channel();
        let panel = Panel::yeni(&ajan);
        std::thread::Builder::new().name("ust-bar".into()).spawn(move || dongu(metin, &ajan, &al))?;
        Ok(UstBar { metin, kanal, son: None, gpu_goruldu: false, panel, kayitlar: Vec::new(), teshis: None })
    }

    /// Kara kutunun tamamlanan her ayrıntılı kaydı buraya gelir.
    pub fn kayit_ekle(&mut self, k: &Olcumler, a: &TeshisAyari) {
        if self.panel.var_mi() {
            // Pencere teşhisi kendisi gösterir.
            self.kayitlar.clear();
            self.teshis = None;
            return;
        }
        self.kayitlar.push(k.clone());
        bildirim::son_sureyi_tut(&mut self.kayitlar, a.pencere_sn);
        self.teshis = teshis(&self.kayitlar, a).first().map(|s| bildirim::cumle(self.metin, s));
    }

    /// Görünüm değişmediyse hiçbir şey yollanmaz.
    /// `gpu_no`: üst barda gösterilecek kartın `Olcum::gpular` içindeki sırası.
    pub fn guncelle(&mut self, ayar: &Ayar, o: &Olcum, gpu_no: usize) {
        // Sürücü sonradan yanıt vermezse öge kaybolmaz, değerler "–" olur.
        self.gpu_goruldu |= ayar.gpu_goster && !o.gpular.is_empty();
        let cpu = Gosterge::cpu(self.metin, ayar, o, gpu_no);
        let gpu = self.gpu_goruldu.then(|| Gosterge::gpu(self.metin, ayar, o, gpu_no));
        let degerler = if self.panel.var_mi() {
            Degerler::default()
        } else {
            Degerler { satirlar: satirlar(self.metin, o, &cpu, gpu.as_ref()), teshis: self.teshis.clone() }
        };
        let yeni = Gorunum { cpu, gpu, degerler };
        if self.son.as_ref() != Some(&yeni) {
            let _ = self.kanal.send(yeni.clone());
            self.son = Some(yeni);
        }
    }
}

/// Ekran okuyucunun cümleleri menüde de okunaklıdır; ikinci bir biçim tutulmaz.
fn satirlar(m: &Metin, o: &Olcum, cpu: &Gosterge, gpu: Option<&Gosterge>) -> Vec<String> {
    let bellek = ram_yuzdesi(o).map_or_else(
        || m.ajan_kullanim_yok.to_owned(),
        |d| doldur(m.ajan_kullanim, &[("deger", &format!("{d:.0}"))]),
    );
    let bellek = format!("{}: {bellek}", m.sayfa_bellek);
    [Some(cpu.aciklama.clone()), Some(bellek), gpu.map(|g| g.aciklama.clone())].into_iter().flatten().collect()
}

/// Oturum D-Bus'ının kopmasını izleyen ayrı bağlantı. ksni kopmayı bildirmez: tutamaç açık görünür,
/// güncellemeler sessizce boşa gider.
struct Hat {
    koptu: Arc<AtomicBool>,
}

impl Hat {
    /// Kopana kadar uyuyan bir iş parçacığı açar.
    fn ac() -> Option<Self> {
        let baglanti = zbus::blocking::Connection::session().ok()?;
        let koptu = Arc::new(AtomicBool::new(false));
        let isaret = koptu.clone();
        std::thread::Builder::new()
            .name("dbus-izle".into())
            .spawn(move || {
                // Bağlantı yaşadıkça mesaj bekler; kopunca hata ya da son gelir.
                zbus::blocking::MessageIterator::from(baglanti).take_while(Result::is_ok).for_each(drop);
                isaret.store(true, Ordering::SeqCst);
            })
            .ok()?;
        Some(Hat { koptu })
    }

    fn koptu(&self) -> bool {
        self.koptu.load(Ordering::SeqCst)
    }
}

/// Bir ögenin D-Bus kaydı.
struct Kayit {
    metin: &'static Metin,
    cihaz: Cihaz,
    tutamac: Option<Handle<Oge>>,
    /// Son yollanan görünüm; öbür öge değişti diye bu öge uyandırılmaz.
    son: Option<(Gosterge, Degerler)>,
    /// Bu andan önce kaydolma denenmez.
    en_erken: Instant,
}

impl Kayit {
    fn yeni(metin: &'static Metin, cihaz: Cihaz) -> Self {
        Kayit { metin, cihaz, tutamac: None, son: None, en_erken: Instant::now() }
    }

    /// Görünümü yollar, öge yoksa oluşturur. Yeni öge oluştuysa `true`.
    fn yenile(&mut self, g: &Gosterge, d: &Degerler, ajan: &Path, isaret: &Arc<AtomicBool>) -> bool {
        if let Some(t) = self.tutamac.as_ref().filter(|t| !t.is_closed()) {
            if self.son.as_ref().is_none_or(|(sg, sd)| (sg, sd) != (g, d)) {
                t.update(|o| o.goster(g.clone(), d.clone()));
                self.son = Some((g.clone(), d.clone()));
            }
            return false;
        }
        self.tutamac = None;
        if Instant::now() < self.en_erken {
            return false;
        }
        let panel = Panel::yeni(ajan);
        let mut oge = Oge {
            metin: self.metin,
            cihaz: self.cihaz,
            gosterge: g.clone(),
            simge: simge::ciz(self.cihaz, g.renk, g.doluluk),
            degerler: d.clone(),
            ajan: ajan.to_owned(),
            panel_var: panel.var_mi(),
            panel,
            otomatik_dosya: otomatik::dosya_yolu(),
            otomatik_acik: false,
            yeniden_kaydoldu: isaret.clone(),
        };
        oge.otomatigi_oku();
        // İzleyici henüz yoksa hata sayılmaz, ortaya çıkınca kaydolunur.
        match oge.assume_sni_available(true).spawn() {
            Ok(t) => {
                self.tutamac = Some(t);
                self.son = Some((g.clone(), d.clone()));
                true
            }
            Err(h) => {
                eprintln!("üst bara bağlanılamadı, yeniden denenecek: {h}");
                self.en_erken = Instant::now() + YENIDEN_DENEME;
                false
            }
        }
    }

    /// Bağlantısı kopan ögeyi bırakır. Yanıt beklenmez: karşı taraf artık yoktur.
    fn birak(&mut self) {
        if let Some(t) = self.tutamac.take() {
            drop(t.shutdown());
        }
        self.en_erken = Instant::now();
    }

    /// Ögeyi kaldırır; biraz sonra yeniden kaydolur.
    fn ertele(&mut self) {
        if let Some(t) = self.tutamac.take() {
            t.shutdown().wait();
        }
        self.en_erken = Instant::now() + SIRA_ARASI;
    }
}

/// Tutamaç kapatılmadan bırakılmaz: ksni 0.3.9, tutamacı kalmayan ögenin veri yolu da kapanınca panikler.
impl Drop for Kayit {
    fn drop(&mut self) {
        self.birak();
    }
}

fn dongu(metin: &'static Metin, ajan: &Path, al: &Receiver<Gorunum>) {
    // İlk ölçüm gelmeden kaydolunmaz; üst barda boş öge görünmez.
    let Ok(mut g) = al.recv() else { return };
    let (mut cpu, mut gpu) = (Kayit::yeni(metin, Cihaz::Islemci), Kayit::yeni(metin, Cihaz::EkranKarti));
    let isaret = Arc::new(AtomicBool::new(false));
    let mut hat = Hat::ac();
    loop {
        if hat.as_ref().is_some_and(Hat::koptu) {
            eprintln!("oturum D-Bus bağlantısı koptu, üst bara yeniden bağlanılacak");
            hat = None;
            gpu.birak();
            cpu.birak();
        }
        // İzleme ögelerden önce kurulur; kurulamıyorsa D-Bus yoktur, ögeler de beklemededir.
        if hat.is_none() {
            hat = Hat::ac();
        }
        let gpu_yeni = g.gpu.as_ref().is_some_and(|og| gpu.yenile(og, &g.degerler, ajan, &isaret));
        let yeniden = isaret.swap(false, Ordering::SeqCst);
        if gpu_yeni || (yeniden && gpu.tutamac.is_some()) {
            cpu.ertele();
        }
        cpu.yenile(&g.cpu, &g.degerler, ajan, &isaret);

        // Ölçüm değişmese de yarım kalan kayıt ve yeniden başlayan üst bar için uyanılır.
        let sure = if cpu.tutamac.is_none() { SIRA_ARASI } else { YENIDEN_DENEME };
        match al.recv_timeout(sure) {
            Ok(y) => g = al.try_iter().last().unwrap_or(y),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

#[cfg(test)]
mod testler {
    use super::*;
    use crate::gecici::GeciciKlasor;
    use ortak::metin::{EN, TR};
    use ortak::olcum::{Bellek, Cekirdek, Cpu, Gpu};

    fn ornek(cpu_c: f32, gpu_c: Option<u32>) -> Olcum {
        Olcum {
            cpu: Cpu {
                kullanim_yuzde: 36.6,
                sicaklik_c: Some(cpu_c),
                cekirdekler: vec![Cekirdek::default()],
                ..Default::default()
            },
            bellek: Bellek { toplam: 200, kullanilan: 50, ..Default::default() },
            gpular: vec![Gpu { kullanim_yuzde: Some(100), sicaklik_c: gpu_c, ..Default::default() }],
            ..Default::default()
        }
    }

    #[test]
    fn yazi_doldurulur() {
        let bicim = "CPU %{cpu} {cpu_sicaklik}°C G{gpu}/{gpu_sicaklik} R{ram} {bilinmez}";
        assert_eq!(yazi(bicim, &Olcum::default(), 0), "CPU %– –°C G–/– R– {bilinmez}");
        assert_eq!(yazi(bicim, &ornek(70.0, None), 0), "CPU %37 70°C G100/– R25 {bilinmez}");
    }

    #[test]
    fn secilen_kart_gosterilir() {
        let mut o = ornek(70.0, Some(60));
        o.gpular.push(Gpu { kullanim_yuzde: Some(7), ..Default::default() });
        let a = Ayar::metinden("");
        assert_eq!(yazi("{gpu}/{gpu_sicaklik}", &o, 1), "7/–");
        assert_eq!(Gosterge::gpu(&TR, &a, &o, 1).renk, a.gpu_rengi);
        assert!(yazi(&a.gpu_bicimi, &o, 9).contains('–'));
    }

    /// Görünen satırlar: (yazı, tıklanır mı).
    fn gorunen(o: &Oge) -> Vec<(String, bool)> {
        let satir = |m: MenuItem<Oge>| match m {
            MenuItem::Standard(s) if s.visible => Some((s.label, s.enabled)),
            _ => None,
        };
        o.menu().into_iter().filter_map(satir).collect()
    }

    #[test]
    fn pencere_yoksa_menude_degerler_durur() {
        let g = GeciciKlasor::yeni();
        let ajan = g.yol().join("sysblackbox-agent");
        let (a, o) = (Ayar::metinden(""), ornek(70.0, Some(60)));
        let (cpu, gpu) = (Gosterge::cpu(&TR, &a, &o, 0), Gosterge::gpu(&TR, &a, &o, 0));
        let degerler =
            |t: Option<&str>| Degerler { satirlar: satirlar(&TR, &o, &cpu, Some(&gpu)), teshis: t.map(str::to_owned) };
        let mut oge = Oge {
            metin: &TR,
            cihaz: Cihaz::Islemci,
            gosterge: cpu.clone(),
            simge: Vec::new(),
            degerler: Degerler::default(),
            panel: Panel::adaylardan(&ajan, &g.yol().join("yok")),
            panel_var: true,
            ajan,
            otomatik_dosya: None,
            otomatik_acik: false,
            yeniden_kaydoldu: Arc::default(),
        };
        oge.goster(cpu.clone(), degerler(None));
        let beklenen = ["İşlemci: kullanım %37, sıcaklık 70 derece", "Bellek: kullanım %25", "Ekran Kartı: kullanım %100, sıcaklık 60 derece"];
        let mut satir: Vec<_> = beklenen.iter().map(|s| (s.to_string(), false)).collect();
        satir.push((TR.ajan_cikis.into(), true));
        assert_eq!(gorunen(&oge), satir);
        let oge_sayisi = oge.menu().len();
        // Alt çizgi kısayol sayılmasın; öge sayısı değişmesin.
        oge.goster(cpu.clone(), degerler(Some("yük: a_b")));
        assert_eq!(gorunen(&oge)[3], ("yük: a__b".to_owned(), false));
        assert_eq!(oge.menu().len(), oge_sayisi);
        // Çift tık sessizce geçer.
        oge.activate(0, 0);

        // Sonradan kurulan pencere menü açılırken görülür.
        std::fs::write(g.yol().join("sysblackbox"), "").unwrap();
        oge.menu_about_to_show();
        assert_eq!(gorunen(&oge), [(TR.ajan_paneli_ac.into(), true), (TR.ajan_cikis.into(), true)]);
        std::fs::remove_file(g.yol().join("sysblackbox")).unwrap();
        oge.menu_about_to_show();
        assert_eq!(gorunen(&oge).len(), 5);
    }

    #[test]
    fn olculemeyen_deger_uydurulmaz() {
        let (a, o) = (Ayar::metinden(""), Olcum::default());
        let s = satirlar(&EN, &o, &Gosterge::cpu(&EN, &a, &o, 0), None);
        assert_eq!(s, ["Processor: usage unknown, temperature unknown", "Memory: usage unknown"]);
    }

    #[test]
    fn son_teshis_pencere_yokken_tutulur() {
        let g = GeciciKlasor::yeni();
        let (kanal, al) = channel();
        let panel = Panel::adaylardan(&g.yol().join("ajan"), &g.yol().join("yok"));
        let mut u =
            UstBar { metin: &TR, kanal, son: None, gpu_goruldu: false, panel, kayitlar: Vec::new(), teshis: None };
        let a = Ayar::metinden("");
        let mut no = 0;
        let mut ekle = |u: &mut UstBar, disk: f64| {
            no += 1;
            let disk_baski = Some(ortak::kayit::Deger::tek(disk));
            u.kayit_ekle(&Olcumler { zaman_ms: no * 10_000, sure_ms: 10_000, disk_baski, ..Default::default() }, &a.teshis);
            u.guncelle(&a, &ornek(50.0, None), 0);
            al.try_iter().last().map(|g| g.degerler.teshis)
        };
        (0..3).for_each(|_| drop(ekle(&mut u, 80.0)));
        assert_eq!(u.teshis.as_deref(), Some(TR.teshis_tur_disk_bekleme));
        assert_eq!(u.son.as_ref().unwrap().degerler.teshis, u.teshis);
        // Sorun geçince satır da gider; kayıtlar birikmez.
        (0..20).for_each(|_| drop(ekle(&mut u, 0.0)));
        assert_eq!((u.teshis.as_ref(), u.kayitlar.len()), (None, 6));
        std::fs::write(g.yol().join("sysblackbox"), "").unwrap();
        ekle(&mut u, 80.0);
        assert!(u.kayitlar.is_empty() && u.son.unwrap().degerler == Degerler::default());
    }

    #[test]
    fn renk_esiklere_gore() {
        let a = Ayar::metinden("");
        let renkler = |c, g| (Gosterge::cpu(&TR, &a, &ornek(c, Some(g)), 0).renk, Gosterge::gpu(&TR, &a, &ornek(c, Some(g)), 0).renk);
        assert_eq!(renkler(79.0, 74), (a.cpu_rengi, a.gpu_rengi));
        assert_eq!(renkler(80.0, 75), (UYARI_RENGI, UYARI_RENGI));
        assert_eq!(renkler(95.0, 87), (KRITIK_RENGI, KRITIK_RENGI));
        assert_ne!(a.cpu_rengi, a.gpu_rengi);
    }

    #[test]
    fn ekran_okuyucu_metni() {
        let a = Ayar::metinden("");
        assert_eq!(Gosterge::cpu(&TR, &a, &ornek(70.0, None), 0).aciklama, "İşlemci: kullanım %37, sıcaklık 70 derece");
        assert_eq!(
            Gosterge::gpu(&EN, &a, &Olcum::default(), 0).aciklama,
            "Graphics: usage unknown, temperature unknown"
        );
    }
}
