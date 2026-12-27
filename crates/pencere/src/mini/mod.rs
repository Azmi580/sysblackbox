//! Küçük yüzen gösterge penceresi (`--mini`).
//!
//! Ana pencereden ayrı süreç olarak çalışır; CPU, GPU (varsa), RAM ve canlı
//! oyun FPS değerlerini küçük, çerçevesiz ve sürüklenebilir bir pencerede gösterir.

mod durum;
mod fps;
mod x11;

use std::cell::{Cell, RefCell};
use std::io;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use adw::prelude::*;
use gtk::{gdk, gio, glib};

use ortak::ayar::Ayar;
use ortak::gorunum::{gorunum_yolu, Palet};
use ortak::metin::{doldur, metin, Dil, Metin};
use ortak::olcum::Olcum;

use crate::bicim::{oran, sicaklik, temiz_sonlu, yuzde_tam, yuzde_tamsayi};
use crate::gorunum;
use crate::grafik::{cizgi_grafik_ciz, CizgiGrafikAyar};
use crate::renk::{
    durum_sinifi_uygula, Durum, RenkPaleti, RAM_KRITIK_YUZDE, RAM_UYARI_YUZDE,
};
use crate::veri::{self, DemoKipi, VeriOlayi};

use self::durum::{KonumTakibi, MiniAyar, MiniBoy, MiniGecmis, SAYDAMLIK_SECENEKLERI};
use self::x11::X11Pencere;

const KURULU_YOL: &str = "/usr/bin/sysblackbox";
const MINI_GRAFIK_GENISLIK: i32 = 56;
const MINI_GRAFIK_YUKSEKLIK: i32 = 18;
const SURUKLEME_ESIGI_PX: f64 = 4.0;
const ILK_VERI_KONTROL_MS: u64 = 80;

/// Yeni bir `sysblackbox` (ana panel veya `--mini`) süreci başlatır.
///
/// Paket güncellemesi sonrası `current_exe()` silinmiş hedefe işaret ederse
/// kurulu `/usr/bin/sysblackbox` ikilisine düşer.
pub(crate) fn surec_ac(
    mini_ac: bool,
    demo: DemoKipi,
    gsk_renderer_kaldir: bool,
) -> io::Result<()> {
    let yol = std::env::current_exe()
        .ok()
        .filter(|y| y.is_file())
        .unwrap_or_else(|| PathBuf::from(KURULU_YOL));

    let mut komut = Command::new(yol);
    if mini_ac {
        komut.arg("--mini");
    }
    match demo {
        DemoKipi::Normal => {
            komut.arg("--demo");
        }
        DemoKipi::Sorun => {
            komut.arg("--demo-sorun");
        }
        DemoKipi::Yok => {}
    }
    if gsk_renderer_kaldir {
        komut.env_remove("GSK_RENDERER");
    }
    komut.stdin(Stdio::null()).process_group(0);

    let mut cocuk = komut.spawn()?;
    let _ = thread::Builder::new()
        .name("sysblackbox-cocuk".to_owned())
        .spawn(move || {
            let _ = cocuk.wait();
        });
    Ok(())
}

fn etiket_guncelle(etiket: &gtk::Label, yeni: &str) {
    if etiket.text().as_str() != yeni {
        etiket.set_text(yeni);
    }
}

fn ipucu_guncelle(widget: &impl WidgetExt, yeni: Option<&str>) {
    let mevcut = widget.tooltip_text();
    if mevcut.as_deref() != yeni {
        widget.set_tooltip_text(yeni);
    }
}

fn gorunurluk_degistir(widget: &impl WidgetExt, gorunur: bool) -> bool {
    if widget.is_visible() != gorunur {
        widget.set_visible(gorunur);
        true
    } else {
        false
    }
}

fn durum_sinifi_temizle(widget: &impl WidgetExt) {
    for sinif in ["durum-normal", "durum-uyari", "durum-kritik"] {
        widget.remove_css_class(sinif);
    }
}

fn etiket_olustur(metin: &str, siniflar: &[&str], genislik: Option<i32>, xalign: f32) -> gtk::Label {
    let etiket = gtk::Label::new(None);
    etiket.set_text(metin);
    etiket.set_xalign(xalign);
    etiket.set_valign(gtk::Align::Center);
    if let Some(w) = genislik {
        etiket.set_width_chars(w);
    }
    for sinif in siniflar {
        etiket.add_css_class(sinif);
    }
    etiket
}

fn mini_grafik_olustur<F>(ciz: F) -> gtk::DrawingArea
where
    F: Fn(&gtk::cairo::Context, i32, i32) + 'static,
{
    let alan = gtk::DrawingArea::new();
    alan.set_content_width(MINI_GRAFIK_GENISLIK);
    alan.set_content_height(MINI_GRAFIK_YUKSEKLIK);
    alan.set_valign(gtk::Align::Center);
    alan.set_draw_func(move |_area, cr, w, h| {
        ciz(cr, w, h);
    });
    alan
}

struct NormalGorunum {
    kok: gtk::Box,
    cpu_etiket: gtk::Label,
    cpu_yuzde: gtk::Label,
    cpu_sicaklik: gtk::Label,
    cpu_grafik: gtk::DrawingArea,
    gpu_etiket: gtk::Label,
    gpu_yuzde: gtk::Label,
    gpu_sicaklik: gtk::Label,
    gpu_grafik: gtk::DrawingArea,
    ram_etiket: gtk::Label,
    ram_yuzde: gtk::Label,
    ram_grafik: gtk::DrawingArea,
    fps_etiket: gtk::Label,
    fps_deger: gtk::Label,
    durum_etiket: gtk::Label,
}

impl NormalGorunum {
    fn yeni(
        m: &'static Metin,
        demo_etkin: bool,
        gecmis: Rc<RefCell<MiniGecmis>>,
        koyu: Rc<Cell<bool>>,
        palet: Rc<Cell<Palet>>,
    ) -> Self {
        let kok = gtk::Box::new(gtk::Orientation::Vertical, 4);

        let izgara = gtk::Grid::new();
        izgara.set_column_spacing(6);
        izgara.set_row_spacing(4);

        // Satır 0: CPU
        let cpu_etiket = etiket_olustur(m.mini_etiket_cpu, &["mini-etiket"], Some(3), 0.0);
        let cpu_yuzde = etiket_olustur("—", &["mini-deger", "sayisal"], Some(4), 1.0);
        let cpu_sicaklik = etiket_olustur("", &["mini-deger", "sayisal"], Some(5), 1.0);
        cpu_sicaklik.set_visible(false);
        let cpu_grafik = {
            let g = gecmis.clone();
            let k = koyu.clone();
            let p = palet.clone();
            mini_grafik_olustur(move |cr, w, h| {
                let renkler = RenkPaleti::al(p.get(), k.get());
                let tampon = g.borrow();
                let ayar = CizgiGrafikAyar::mini_yuzde();
                cizgi_grafik_ciz(cr, w, h, &[(&tampon.cpu, renkler.cpu)], &ayar, &renkler);
            })
        };
        izgara.attach(&cpu_etiket, 0, 0, 1, 1);
        izgara.attach(&cpu_yuzde, 1, 0, 1, 1);
        izgara.attach(&cpu_sicaklik, 2, 0, 1, 1);
        izgara.attach(&cpu_grafik, 3, 0, 1, 1);

        // Satır 1: GPU (ölçümde GPU gelene kadar gizli)
        let gpu_etiket = etiket_olustur(m.mini_etiket_gpu, &["mini-etiket"], Some(3), 0.0);
        let gpu_yuzde = etiket_olustur("—", &["mini-deger", "sayisal"], Some(4), 1.0);
        let gpu_sicaklik = etiket_olustur("", &["mini-deger", "sayisal"], Some(5), 1.0);
        let gpu_grafik = {
            let g = gecmis.clone();
            let k = koyu.clone();
            let p = palet.clone();
            mini_grafik_olustur(move |cr, w, h| {
                let renkler = RenkPaleti::al(p.get(), k.get());
                let tampon = g.borrow();
                if tampon.gpu_var() {
                    let ayar = CizgiGrafikAyar::mini_yuzde();
                    cizgi_grafik_ciz(cr, w, h, &[(&tampon.gpu, renkler.gpu)], &ayar, &renkler);
                }
            })
        };
        gpu_etiket.set_visible(false);
        gpu_yuzde.set_visible(false);
        gpu_sicaklik.set_visible(false);
        gpu_grafik.set_visible(false);
        izgara.attach(&gpu_etiket, 0, 1, 1, 1);
        izgara.attach(&gpu_yuzde, 1, 1, 1, 1);
        izgara.attach(&gpu_sicaklik, 2, 1, 1, 1);
        izgara.attach(&gpu_grafik, 3, 1, 1, 1);

        // Satır 2: RAM (sütun 2 boş bırakılarak sıcaklık sütunuyla hiza korunur)
        let ram_etiket = etiket_olustur(m.mini_etiket_ram, &["mini-etiket"], Some(3), 0.0);
        let ram_yuzde = etiket_olustur("—", &["mini-deger", "sayisal"], Some(4), 1.0);
        let ram_grafik = {
            let g = gecmis;
            let k = koyu;
            let p = palet;
            mini_grafik_olustur(move |cr, w, h| {
                let renkler = RenkPaleti::al(p.get(), k.get());
                let tampon = g.borrow();
                let ayar = CizgiGrafikAyar::mini_yuzde();
                cizgi_grafik_ciz(cr, w, h, &[(&tampon.ram, renkler.bellek)], &ayar, &renkler);
            })
        };
        izgara.attach(&ram_etiket, 0, 2, 1, 1);
        izgara.attach(&ram_yuzde, 1, 2, 1, 1);
        izgara.attach(&ram_grafik, 3, 2, 1, 1);

        // Satır 3: FPS (yalnız canlı oyun kaydı varken görünür)
        let fps_etiket = etiket_olustur(m.mini_etiket_fps, &["mini-etiket"], Some(3), 0.0);
        let fps_deger = etiket_olustur("", &["mini-deger", "sayisal"], Some(5), 1.0);
        fps_etiket.set_visible(false);
        fps_deger.set_visible(false);
        izgara.attach(&fps_etiket, 0, 3, 1, 1);
        izgara.attach(&fps_deger, 1, 3, 2, 1);

        let durum_etiket = etiket_olustur(m.ajana_baglaniliyor, &["mini-durum"], None, 0.0);
        durum_etiket.set_visible(!demo_etkin);

        kok.append(&izgara);
        kok.append(&durum_etiket);

        Self {
            kok,
            cpu_etiket,
            cpu_yuzde,
            cpu_sicaklik,
            cpu_grafik,
            gpu_etiket,
            gpu_yuzde,
            gpu_sicaklik,
            gpu_grafik,
            ram_etiket,
            ram_yuzde,
            ram_grafik,
            fps_etiket,
            fps_deger,
            durum_etiket,
        }
    }

    fn gpu_gorunurluk_ayarla(&self, gorunur: bool) -> bool {
        let mut degisti = false;
        degisti |= gorunurluk_degistir(&self.gpu_etiket, gorunur);
        degisti |= gorunurluk_degistir(&self.gpu_yuzde, gorunur);
        if !gorunur {
            degisti |= gorunurluk_degistir(&self.gpu_sicaklik, false);
        }
        degisti |= gorunurluk_degistir(&self.gpu_grafik, gorunur);
        degisti
    }

    fn fps_gorunurluk_ayarla(&self, gorunur: bool) -> bool {
        let mut degisti = false;
        degisti |= gorunurluk_degistir(&self.fps_etiket, gorunur);
        degisti |= gorunurluk_degistir(&self.fps_deger, gorunur);
        degisti
    }

    fn cpu_ipucu_ayarla(&self, ipucu: Option<&str>) {
        ipucu_guncelle(&self.cpu_etiket, ipucu);
        ipucu_guncelle(&self.cpu_yuzde, ipucu);
        ipucu_guncelle(&self.cpu_sicaklik, ipucu);
        ipucu_guncelle(&self.cpu_grafik, ipucu);
    }

    fn gpu_ipucu_ayarla(&self, ipucu: Option<&str>) {
        ipucu_guncelle(&self.gpu_etiket, ipucu);
        ipucu_guncelle(&self.gpu_yuzde, ipucu);
        ipucu_guncelle(&self.gpu_sicaklik, ipucu);
        ipucu_guncelle(&self.gpu_grafik, ipucu);
    }

    fn ram_ipucu_ayarla(&self, ipucu: Option<&str>) {
        ipucu_guncelle(&self.ram_etiket, ipucu);
        ipucu_guncelle(&self.ram_yuzde, ipucu);
        ipucu_guncelle(&self.ram_grafik, ipucu);
    }

    fn fps_ipucu_ayarla(&self, ipucu: Option<&str>) {
        ipucu_guncelle(&self.fps_etiket, ipucu);
        ipucu_guncelle(&self.fps_deger, ipucu);
    }

    fn grafikleri_ciz(&self) {
        self.cpu_grafik.queue_draw();
        if self.gpu_grafik.is_visible() {
            self.gpu_grafik.queue_draw();
        }
        self.ram_grafik.queue_draw();
    }
}

struct KucukGorunum {
    kok: gtk::Box,
    cpu_grup: gtk::Box,
    cpu_yuzde: gtk::Label,
    cpu_sicaklik: gtk::Label,
    gpu_ayirici: gtk::Label,
    gpu_grup: gtk::Box,
    gpu_yuzde: gtk::Label,
    gpu_sicaklik: gtk::Label,
    ram_grup: gtk::Box,
    ram_yuzde: gtk::Label,
    fps_ayirici: gtk::Label,
    fps_grup: gtk::Box,
    fps_deger: gtk::Label,
    durum_ayirici: gtk::Label,
    durum_etiket: gtk::Label,
}

impl KucukGorunum {
    fn yeni(m: &'static Metin, demo_etkin: bool) -> Self {
        let kok = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        kok.set_valign(gtk::Align::Center);

        // CPU
        let cpu_grup = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        let cpu_etiket = etiket_olustur(m.mini_etiket_cpu, &["mini-etiket"], None, 0.0);
        let cpu_yuzde = etiket_olustur("—", &["mini-deger", "sayisal"], Some(4), 1.0);
        let cpu_sicaklik = etiket_olustur("", &["mini-deger", "sayisal"], Some(5), 1.0);
        cpu_sicaklik.set_visible(false);
        cpu_grup.append(&cpu_etiket);
        cpu_grup.append(&cpu_yuzde);
        cpu_grup.append(&cpu_sicaklik);

        // GPU
        let gpu_ayirici = etiket_olustur("·", &["mini-ayirici"], None, 0.5);
        let gpu_grup = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        let gpu_etiket = etiket_olustur(m.mini_etiket_gpu, &["mini-etiket"], None, 0.0);
        let gpu_yuzde = etiket_olustur("—", &["mini-deger", "sayisal"], Some(4), 1.0);
        let gpu_sicaklik = etiket_olustur("", &["mini-deger", "sayisal"], Some(5), 1.0);
        gpu_sicaklik.set_visible(false);
        gpu_grup.append(&gpu_etiket);
        gpu_grup.append(&gpu_yuzde);
        gpu_grup.append(&gpu_sicaklik);
        gpu_ayirici.set_visible(false);
        gpu_grup.set_visible(false);

        // RAM
        let ram_ayirici = etiket_olustur("·", &["mini-ayirici"], None, 0.5);
        let ram_grup = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        let ram_etiket = etiket_olustur(m.mini_etiket_ram, &["mini-etiket"], None, 0.0);
        let ram_yuzde = etiket_olustur("—", &["mini-deger", "sayisal"], Some(4), 1.0);
        ram_grup.append(&ram_etiket);
        ram_grup.append(&ram_yuzde);

        // FPS
        let fps_ayirici = etiket_olustur("·", &["mini-ayirici"], None, 0.5);
        let fps_grup = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        let fps_etiket = etiket_olustur(m.mini_etiket_fps, &["mini-etiket"], None, 0.0);
        let fps_deger = etiket_olustur("", &["mini-deger", "sayisal"], Some(4), 1.0);
        fps_grup.append(&fps_etiket);
        fps_grup.append(&fps_deger);
        fps_ayirici.set_visible(false);
        fps_grup.set_visible(false);

        // Bağlantı durumu
        let durum_ayirici = etiket_olustur("·", &["mini-ayirici"], None, 0.5);
        let durum_etiket = etiket_olustur(m.ajana_baglaniliyor, &["mini-durum"], None, 0.0);
        durum_ayirici.set_visible(!demo_etkin);
        durum_etiket.set_visible(!demo_etkin);

        kok.append(&cpu_grup);
        kok.append(&gpu_ayirici);
        kok.append(&gpu_grup);
        kok.append(&ram_ayirici);
        kok.append(&ram_grup);
        kok.append(&fps_ayirici);
        kok.append(&fps_grup);
        kok.append(&durum_ayirici);
        kok.append(&durum_etiket);

        Self {
            kok,
            cpu_grup,
            cpu_yuzde,
            cpu_sicaklik,
            gpu_ayirici,
            gpu_grup,
            gpu_yuzde,
            gpu_sicaklik,
            ram_grup,
            ram_yuzde,
            fps_ayirici,
            fps_grup,
            fps_deger,
            durum_ayirici,
            durum_etiket,
        }
    }

    fn gpu_gorunurluk_ayarla(&self, gorunur: bool) -> bool {
        let mut degisti = false;
        degisti |= gorunurluk_degistir(&self.gpu_ayirici, gorunur);
        degisti |= gorunurluk_degistir(&self.gpu_grup, gorunur);
        degisti
    }

    fn fps_gorunurluk_ayarla(&self, gorunur: bool) -> bool {
        let mut degisti = false;
        degisti |= gorunurluk_degistir(&self.fps_ayirici, gorunur);
        degisti |= gorunurluk_degistir(&self.fps_grup, gorunur);
        degisti
    }

    fn durum_gorunurluk_ayarla(&self, gorunur: bool) -> bool {
        let mut degisti = false;
        degisti |= gorunurluk_degistir(&self.durum_ayirici, gorunur);
        degisti |= gorunurluk_degistir(&self.durum_etiket, gorunur);
        degisti
    }
}

struct MiniDurum {
    pencere: gtk::ApplicationWindow,
    ic_kutu: gtk::Box,
    normal: NormalGorunum,
    kucuk: KucukGorunum,
    ayar: Ayar,
    mini_ayar: MiniAyar,
    dil: Dil,
    demo: DemoKipi,
    bagli: bool,
    son_fps: Option<u32>,
    gecmis: Rc<RefCell<MiniGecmis>>,
    veri_rx: Receiver<VeriOlayi>,
    fps_rx: Receiver<Option<u32>>,
    x11: Option<X11Pencere>,
    ilk_konum_uygulandi: bool,
    kullanici_tasidi: bool,
    konum_takibi: KonumTakibi,
    gorunum_izleyici: Option<gio::FileMonitor>,
}

impl MiniDurum {
    fn boy_uygula(&mut self, yeni_boy: MiniBoy, kaydet: bool) -> bool {
        let degisti = self.mini_ayar.boy != yeni_boy;
        self.mini_ayar.boy = yeni_boy;

        let normal_mi = yeni_boy == MiniBoy::Normal;
        self.normal.kok.set_visible(normal_mi);
        self.kucuk.kok.set_visible(!normal_mi);
        if normal_mi {
            self.ic_kutu.remove_css_class("mini-kucuk");
            self.normal.grafikleri_ciz();
        } else {
            self.ic_kutu.add_css_class("mini-kucuk");
        }
        self.pencere.set_default_size(-1, -1);

        if kaydet && degisti && !self.demo.etkin() {
            durum::mini_ayar_kaydet(self.mini_ayar);
        }
        degisti
    }

    fn saydamlik_uygula(&mut self, yeni_saydamlik: u8, kaydet: bool) {
        if !SAYDAMLIK_SECENEKLERI.contains(&yeni_saydamlik) {
            return;
        }
        let degisti = self.mini_ayar.saydamlik != yeni_saydamlik;
        self.mini_ayar.saydamlik = yeni_saydamlik;
        self.ic_kutu.set_opacity(f64::from(yeni_saydamlik) / 100.0);
        if kaydet && degisti && !self.demo.etkin() {
            durum::mini_ayar_kaydet(self.mini_ayar);
        }
    }

    fn grafikleri_yenile(&self) {
        if self.mini_ayar.boy == MiniBoy::Normal {
            self.normal.grafikleri_ciz();
        }
    }

    fn olcum_yansit(&mut self, olcum: &Olcum) -> bool {
        let dil = self.dil;
        let m = metin(dil);
        let mut boyut_degisti = false;

        self.bagli = true;
        boyut_degisti |= gorunurluk_degistir(&self.normal.durum_etiket, false);
        boyut_degisti |= self.kucuk.durum_gorunurluk_ayarla(false);

        // CPU
        let cpu_yuzde_s = yuzde_tam(olcum.cpu.kullanim_yuzde, dil);
        etiket_guncelle(&self.normal.cpu_yuzde, &cpu_yuzde_s);
        etiket_guncelle(&self.kucuk.cpu_yuzde, &cpu_yuzde_s);

        match olcum.cpu.sicaklik_c.and_then(temiz_sonlu) {
            Some(s) => {
                let d = Durum::esikten(
                    f64::from(s),
                    self.ayar.cpu_sicaklik_uyari_c as f64,
                    self.ayar.cpu_sicaklik_kritik_c as f64,
                );
                let sic_s = sicaklik(s);
                etiket_guncelle(&self.normal.cpu_sicaklik, &sic_s);
                etiket_guncelle(&self.kucuk.cpu_sicaklik, &sic_s);
                boyut_degisti |= gorunurluk_degistir(&self.normal.cpu_sicaklik, true);
                boyut_degisti |= gorunurluk_degistir(&self.kucuk.cpu_sicaklik, true);
                durum_sinifi_uygula(&self.normal.cpu_sicaklik, d);
                durum_sinifi_uygula(&self.kucuk.cpu_sicaklik, d);
                let ipucu = doldur(
                    m.mini_ipucu_cpu_sicaklik,
                    &[
                        ("kullanim", &cpu_yuzde_s),
                        ("sicaklik", &sic_s),
                        ("durum", d.yazi(m)),
                    ],
                );
                self.normal.cpu_ipucu_ayarla(Some(&ipucu));
                ipucu_guncelle(&self.kucuk.cpu_grup, Some(&ipucu));
            }
            None => {
                etiket_guncelle(&self.normal.cpu_sicaklik, "");
                etiket_guncelle(&self.kucuk.cpu_sicaklik, "");
                boyut_degisti |= gorunurluk_degistir(&self.normal.cpu_sicaklik, false);
                boyut_degisti |= gorunurluk_degistir(&self.kucuk.cpu_sicaklik, false);
                durum_sinifi_temizle(&self.normal.cpu_sicaklik);
                durum_sinifi_temizle(&self.kucuk.cpu_sicaklik);
                let ipucu = doldur(m.mini_ipucu_cpu, &[("kullanim", &cpu_yuzde_s)]);
                self.normal.cpu_ipucu_ayarla(Some(&ipucu));
                ipucu_guncelle(&self.kucuk.cpu_grup, Some(&ipucu));
            }
        }

        // GPU
        if let Some(gpu) = olcum.gpular.first() {
            boyut_degisti |= self.normal.gpu_gorunurluk_ayarla(true);
            boyut_degisti |= self.kucuk.gpu_gorunurluk_ayarla(true);

            let gpu_yuzde_s = gpu
                .kullanim_yuzde
                .map(|k| yuzde_tamsayi(k, dil))
                .unwrap_or_else(|| m.durum_etkin.to_owned());
            etiket_guncelle(&self.normal.gpu_yuzde, &gpu_yuzde_s);
            etiket_guncelle(&self.kucuk.gpu_yuzde, &gpu_yuzde_s);

            match gpu.sicaklik_c {
                Some(s) => {
                    let d = Durum::esikten(
                        f64::from(s),
                        self.ayar.gpu_sicaklik_uyari_c as f64,
                        self.ayar.gpu_sicaklik_kritik_c as f64,
                    );
                    let sic_s = format!("{s}°C");
                    etiket_guncelle(&self.normal.gpu_sicaklik, &sic_s);
                    etiket_guncelle(&self.kucuk.gpu_sicaklik, &sic_s);
                    boyut_degisti |= gorunurluk_degistir(&self.normal.gpu_sicaklik, true);
                    boyut_degisti |= gorunurluk_degistir(&self.kucuk.gpu_sicaklik, true);
                    durum_sinifi_uygula(&self.normal.gpu_sicaklik, d);
                    durum_sinifi_uygula(&self.kucuk.gpu_sicaklik, d);
                    let ipucu = doldur(
                        m.mini_ipucu_gpu_sicaklik,
                        &[
                            ("kullanim", &gpu_yuzde_s),
                            ("sicaklik", &sic_s),
                            ("durum", d.yazi(m)),
                        ],
                    );
                    self.normal.gpu_ipucu_ayarla(Some(&ipucu));
                    ipucu_guncelle(&self.kucuk.gpu_grup, Some(&ipucu));
                }
                None => {
                    etiket_guncelle(&self.normal.gpu_sicaklik, "");
                    etiket_guncelle(&self.kucuk.gpu_sicaklik, "");
                    boyut_degisti |= gorunurluk_degistir(&self.normal.gpu_sicaklik, false);
                    boyut_degisti |= gorunurluk_degistir(&self.kucuk.gpu_sicaklik, false);
                    durum_sinifi_temizle(&self.normal.gpu_sicaklik);
                    durum_sinifi_temizle(&self.kucuk.gpu_sicaklik);
                    let ipucu = doldur(m.mini_ipucu_gpu, &[("kullanim", &gpu_yuzde_s)]);
                    self.normal.gpu_ipucu_ayarla(Some(&ipucu));
                    ipucu_guncelle(&self.kucuk.gpu_grup, Some(&ipucu));
                }
            }
        } else {
            boyut_degisti |= self.normal.gpu_gorunurluk_ayarla(false);
            boyut_degisti |= self.kucuk.gpu_gorunurluk_ayarla(false);
            self.normal.gpu_ipucu_ayarla(None);
            ipucu_guncelle(&self.kucuk.gpu_grup, None);
        }

        // RAM
        let ram_yuzde = oran(olcum.bellek.kullanilan, olcum.bellek.toplam) * 100.0;
        let ram_durum = Durum::esikten(ram_yuzde, RAM_UYARI_YUZDE, RAM_KRITIK_YUZDE);
        let ram_s = yuzde_tam(ram_yuzde as f32, dil);
        etiket_guncelle(&self.normal.ram_yuzde, &ram_s);
        etiket_guncelle(&self.kucuk.ram_yuzde, &ram_s);
        durum_sinifi_uygula(&self.normal.ram_yuzde, ram_durum);
        durum_sinifi_uygula(&self.kucuk.ram_yuzde, ram_durum);
        let ram_ipucu = doldur(
            m.mini_ipucu_ram,
            &[("yuzde", &ram_s), ("durum", ram_durum.yazi(m))],
        );
        self.normal.ram_ipucu_ayarla(Some(&ram_ipucu));
        ipucu_guncelle(&self.kucuk.ram_grup, Some(&ram_ipucu));

        self.grafikleri_yenile();

        if boyut_degisti {
            self.pencere.set_default_size(-1, -1);
        }
        boyut_degisti
    }

    fn baglanti_durumu(&mut self, mesaj: &str, temizle_gerekli: bool) -> bool {
        let mut boyut_degisti = false;
        self.bagli = false;

        etiket_guncelle(&self.normal.durum_etiket, mesaj);
        etiket_guncelle(&self.kucuk.durum_etiket, mesaj);
        boyut_degisti |= gorunurluk_degistir(&self.normal.durum_etiket, true);
        boyut_degisti |= self.kucuk.durum_gorunurluk_ayarla(true);

        if temizle_gerekli {
            if let Ok(mut g) = self.gecmis.try_borrow_mut() {
                g.temizle();
            }
            etiket_guncelle(&self.normal.cpu_yuzde, "—");
            etiket_guncelle(&self.kucuk.cpu_yuzde, "—");
            etiket_guncelle(&self.normal.cpu_sicaklik, "");
            etiket_guncelle(&self.kucuk.cpu_sicaklik, "");
            boyut_degisti |= gorunurluk_degistir(&self.normal.cpu_sicaklik, false);
            boyut_degisti |= gorunurluk_degistir(&self.kucuk.cpu_sicaklik, false);
            durum_sinifi_temizle(&self.normal.cpu_sicaklik);
            durum_sinifi_temizle(&self.kucuk.cpu_sicaklik);
            self.normal.cpu_ipucu_ayarla(None);
            ipucu_guncelle(&self.kucuk.cpu_grup, None);

            boyut_degisti |= self.normal.gpu_gorunurluk_ayarla(false);
            boyut_degisti |= self.kucuk.gpu_gorunurluk_ayarla(false);
            etiket_guncelle(&self.normal.gpu_yuzde, "—");
            etiket_guncelle(&self.kucuk.gpu_yuzde, "—");
            etiket_guncelle(&self.normal.gpu_sicaklik, "");
            etiket_guncelle(&self.kucuk.gpu_sicaklik, "");
            boyut_degisti |= gorunurluk_degistir(&self.kucuk.gpu_sicaklik, false);
            durum_sinifi_temizle(&self.normal.gpu_sicaklik);
            durum_sinifi_temizle(&self.kucuk.gpu_sicaklik);
            self.normal.gpu_ipucu_ayarla(None);
            ipucu_guncelle(&self.kucuk.gpu_grup, None);

            etiket_guncelle(&self.normal.ram_yuzde, "—");
            etiket_guncelle(&self.kucuk.ram_yuzde, "—");
            durum_sinifi_temizle(&self.normal.ram_yuzde);
            durum_sinifi_temizle(&self.kucuk.ram_yuzde);
            self.normal.ram_ipucu_ayarla(None);
            ipucu_guncelle(&self.kucuk.ram_grup, None);

            self.grafikleri_yenile();
        }

        if boyut_degisti {
            self.pencere.set_default_size(-1, -1);
        }
        boyut_degisti
    }

    fn fps_guncelle(&mut self, yeni: Option<u32>) -> bool {
        if self.son_fps == yeni {
            return false;
        }
        self.son_fps = yeni;
        let m = metin(self.dil);
        let mut boyut_degisti = false;

        match yeni {
            Some(fps) => {
                let fps_s = fps.to_string();
                etiket_guncelle(&self.normal.fps_deger, &fps_s);
                etiket_guncelle(&self.kucuk.fps_deger, &fps_s);
                boyut_degisti |= self.normal.fps_gorunurluk_ayarla(true);
                boyut_degisti |= self.kucuk.fps_gorunurluk_ayarla(true);
                let ipucu = doldur(m.mini_ipucu_fps, &[("fps", &fps_s)]);
                self.normal.fps_ipucu_ayarla(Some(&ipucu));
                ipucu_guncelle(&self.kucuk.fps_grup, Some(&ipucu));
            }
            None => {
                boyut_degisti |= self.normal.fps_gorunurluk_ayarla(false);
                boyut_degisti |= self.kucuk.fps_gorunurluk_ayarla(false);
                self.normal.fps_ipucu_ayarla(None);
                ipucu_guncelle(&self.kucuk.fps_grup, None);
            }
        }

        if boyut_degisti {
            self.pencere.set_default_size(-1, -1);
        }
        boyut_degisti
    }
}

/// Boyut veya satır değişiminden sonra X11 penceresini sağ üste ya da ekran içine hizalar.
fn ekran_icine_hizala(d: &Rc<RefCell<MiniDurum>>) {
    let d_k = d.clone();
    glib::idle_add_local_once(move || {
        let Ok(st) = d_k.try_borrow() else {
            return;
        };
        if !st.ilk_konum_uygulandi || st.konum_takibi.aktif() {
            return;
        }
        let (Some(ref x11_p), Some(surface)) = (&st.x11, st.pencere.surface()) else {
            return;
        };
        let ekranlar = x11::ekran_alanlari(&surface.display());
        let (_, dogal) = st.pencere.preferred_size();
        let boyut = (
            if dogal.width() > 0 {
                dogal.width()
            } else {
                st.pencere.width().max(1)
            },
            if dogal.height() > 0 {
                dogal.height()
            } else {
                st.pencere.height().max(1)
            },
        );
        if st.mini_ayar.konum().is_none() && !st.kullanici_tasidi {
            if let Some((x, y)) = durum::hedef_konum_hesapla(None, boyut, &ekranlar) {
                x11_p.konum_ayarla(x, y);
            }
        } else if let Some(mevcut) = x11_p.konum_oku() {
            if let Some(hedef) = durum::hedef_konum_hesapla(Some(mevcut), boyut, &ekranlar) {
                if hedef != mevcut {
                    x11_p.konum_ayarla(hedef.0, hedef.1);
                }
            }
        }
    });
}

/// Veri/FPS kanallarını boşaltıp son durumu arayüze yansıtır ve etkinse X11 konum takibini yürütür.
fn olaylari_tuket(d: &Rc<RefCell<MiniDurum>>, m: &'static Metin) {
    let yeniden_hizala = {
        let Ok(mut st) = d.try_borrow_mut() else {
            return;
        };

        let mut son_olcum: Option<Olcum> = None;
        let mut son_baglanti_olayi: Option<VeriOlayi> = None;

        loop {
            match st.veri_rx.try_recv() {
                Ok(VeriOlayi::TopluOlcum(yigin)) => {
                    if let Ok(mut g) = st.gecmis.try_borrow_mut() {
                        for satir in yigin {
                            g.ekle(&satir.ajan.olcum);
                            son_olcum = Some(satir.ajan.olcum);
                        }
                    }
                    son_baglanti_olayi = None;
                }
                Ok(VeriOlayi::Olcum(satir)) => {
                    if let Ok(mut g) = st.gecmis.try_borrow_mut() {
                        g.ekle(&satir.ajan.olcum);
                    }
                    son_olcum = Some(satir.ajan.olcum);
                    son_baglanti_olayi = None;
                }
                Ok(VeriOlayi::Baglaniliyor) => {
                    son_olcum = None;
                    son_baglanti_olayi = Some(VeriOlayi::Baglaniliyor);
                }
                Ok(VeriOlayi::Koptu) => {
                    son_olcum = None;
                    son_baglanti_olayi = Some(VeriOlayi::Koptu);
                }
                Err(std::sync::mpsc::TryRecvError::Empty)
                | Err(std::sync::mpsc::TryRecvError::Disconnected) => break,
            }
        }

        let mut boyut_degisti = false;
        if let Some(olcum) = son_olcum {
            boyut_degisti |= st.olcum_yansit(&olcum);
        } else if let Some(olay) = son_baglanti_olayi {
            match olay {
                VeriOlayi::Baglaniliyor => {
                    let temizle = st.bagli;
                    boyut_degisti |= st.baglanti_durumu(m.ajana_baglaniliyor, temizle);
                }
                VeriOlayi::Koptu => {
                    boyut_degisti |= st.baglanti_durumu(m.ajan_baglantisi_kesildi, true);
                }
                VeriOlayi::TopluOlcum(_) | VeriOlayi::Olcum(_) => {}
            }
        }

        let mut son_fps: Option<Option<u32>> = None;
        while let Ok(f) = st.fps_rx.try_recv() {
            son_fps = Some(f);
        }
        if let Some(fps_deger) = son_fps {
            boyut_degisti |= st.fps_guncelle(fps_deger);
        }

        if st.konum_takibi.aktif() {
            if let Some((mevcut, sol_basili)) =
                st.x11.as_ref().and_then(X11Pencere::konum_ve_sol_basili)
            {
                if let Some(kararli) = st.konum_takibi.guncelle(mevcut, sol_basili) {
                    st.mini_ayar.konum_ayarla(Some(kararli));
                    if !st.demo.etkin() {
                        durum::mini_ayar_kaydet(st.mini_ayar);
                    }
                }
            }
        }

        boyut_degisti && st.ilk_konum_uygulandi && st.x11.is_some() && !st.konum_takibi.aktif()
    };

    if yeniden_hizala {
        ekran_icine_hizala(d);
    }
}

fn baglam_menusu_olustur(m: &'static Metin, dil: Dil, x11_oturum: bool) -> gio::Menu {
    let menu = gio::Menu::new();

    let bolum_panel = gio::Menu::new();
    bolum_panel.append(Some(m.mini_paneli_ac), Some("win.paneli-ac"));
    menu.append_section(None, &bolum_panel);

    let bolum_ayar = gio::Menu::new();
    let boy_menu = gio::Menu::new();
    boy_menu.append(Some(m.mini_boy_kucuk), Some("win.boy::kucuk"));
    boy_menu.append(Some(m.mini_boy_normal), Some("win.boy::normal"));
    bolum_ayar.append_submenu(Some(m.mini_menu_boy), &boy_menu);

    let saydamlik_menu = gio::Menu::new();
    for s in SAYDAMLIK_SECENEKLERI {
        let etiket = yuzde_tamsayi(u32::from(s), dil);
        let eylem = format!("win.saydamlik::{s}");
        saydamlik_menu.append(Some(&etiket), Some(&eylem));
    }
    bolum_ayar.append_submenu(Some(m.mini_menu_saydamlik), &saydamlik_menu);
    menu.append_section(None, &bolum_ayar);

    if !x11_oturum {
        let bolum_wayland = gio::Menu::new();
        bolum_wayland.append(Some(m.mini_wayland_not), Some("win.wayland-not"));
        menu.append_section(None, &bolum_wayland);
    }

    let bolum_kapat = gio::Menu::new();
    bolum_kapat.append(Some(m.mini_kapat), Some("win.kapat"));
    menu.append_section(None, &bolum_kapat);

    menu
}

/// Yüzen gösterge penceresini oluşturur, X11/Wayland davranışlarını ve veri akışını bağlar.
pub fn kur(app: &adw::Application, demo: DemoKipi, dil: Dil, bizim_gsk_renderer: bool) {
    let m = metin(dil);
    let ayar = Ayar::yukle();
    let mini_ayar = if demo.etkin() {
        MiniAyar::default()
    } else {
        durum::mini_ayar_yukle()
    };

    let baslangic_gorunum = gorunum::yukle();
    gorunum::tema_uygula(baslangic_gorunum.tema);

    let stil_yoneticisi = adw::StyleManager::default();
    let koyu = Rc::new(Cell::new(stil_yoneticisi.is_dark()));
    let palet = Rc::new(Cell::new(baslangic_gorunum.palet));
    let gecmis = Rc::new(RefCell::new(MiniGecmis::yeni(
        ayar.yuzen_gosterge.grafik_sn,
        ayar.yenileme_ms,
    )));

    let pencere = gtk::ApplicationWindow::builder()
        .application(app)
        .title(m.mini_pencere_baslik)
        .decorated(false)
        .resizable(false)
        .build();
    pencere.add_css_class("mini-pencere");
    if koyu.get() {
        pencere.add_css_class("koyu");
    }

    let kap = gtk::Box::new(gtk::Orientation::Vertical, 0);
    pencere.set_child(Some(&kap));

    let ic_kutu = gtk::Box::new(gtk::Orientation::Vertical, 0);
    ic_kutu.add_css_class("mini-kutu");
    ic_kutu.set_opacity(f64::from(mini_ayar.saydamlik) / 100.0);
    kap.append(&ic_kutu);

    let normal = NormalGorunum::yeni(m, demo.etkin(), gecmis.clone(), koyu.clone(), palet.clone());
    let kucuk = KucukGorunum::yeni(m, demo.etkin());
    ic_kutu.append(&normal.kok);
    ic_kutu.append(&kucuk.kok);

    // Arka plan veri ve FPS okuyucuları
    let durdur = Arc::new(AtomicBool::new(false));
    let veri_rx = veri::baslat(demo, dil, ayar.yenileme_ms, durdur.clone());
    let fps_rx = fps::baslat(demo, ayar.yuzen_gosterge.fps_yenileme_ms, durdur.clone());

    let durum = Rc::new(RefCell::new(MiniDurum {
        pencere: pencere.clone(),
        ic_kutu: ic_kutu.clone(),
        normal,
        kucuk,
        ayar: ayar.clone(),
        mini_ayar,
        dil,
        demo,
        bagli: false,
        son_fps: None,
        gecmis: gecmis.clone(),
        veri_rx,
        fps_rx,
        x11: None,
        ilk_konum_uygulandi: false,
        kullanici_tasidi: false,
        konum_takibi: KonumTakibi::yeni(),
        gorunum_izleyici: None,
    }));

    durum.borrow_mut().boy_uygula(mini_ayar.boy, false);

    // Sağ tık ve klavye bağlam menüsü
    let x11_oturum = gdk::Display::default()
        .is_some_and(|d| d.downcast_ref::<gdk4_x11::X11Display>().is_some());
    let menu = baglam_menusu_olustur(m, dil, x11_oturum);
    let popover = gtk::PopoverMenu::from_model(Some(&menu));
    popover.set_parent(&kap);
    popover.set_has_arrow(false);

    // Pencere eylemleri
    {
        let eylem = gio::SimpleAction::new("paneli-ac", None);
        eylem.connect_activate(move |_, _| {
            if let Err(e) = surec_ac(false, demo, bizim_gsk_renderer) {
                let mesaj = doldur(m.mini_panel_acilamadi, &[("hata", &e.to_string())]);
                eprintln!("sysblackbox: {mesaj}");
            }
        });
        pencere.add_action(&eylem);
    }
    {
        let eylem = gio::SimpleAction::new_stateful(
            "boy",
            Some(glib::VariantTy::STRING),
            &mini_ayar.boy.anahtar().to_variant(),
        );
        let d = durum.clone();
        eylem.connect_activate(move |a, param| {
            let Some(yeni_boy) = param
                .and_then(|v| v.get::<String>())
                .and_then(|s| MiniBoy::anahtardan(&s))
            else {
                return;
            };
            a.set_state(&yeni_boy.anahtar().to_variant());
            let degisti = d
                .try_borrow_mut()
                .map(|mut st| st.boy_uygula(yeni_boy, true))
                .unwrap_or(false);
            if degisti {
                ekran_icine_hizala(&d);
            }
        });
        pencere.add_action(&eylem);
    }
    {
        let eylem = gio::SimpleAction::new_stateful(
            "saydamlik",
            Some(glib::VariantTy::STRING),
            &mini_ayar.saydamlik.to_string().to_variant(),
        );
        let d = durum.clone();
        eylem.connect_activate(move |a, param| {
            let Some(deger) = param
                .and_then(|v| v.get::<String>())
                .and_then(|s| s.parse::<u8>().ok())
                .filter(|s| SAYDAMLIK_SECENEKLERI.contains(s))
            else {
                return;
            };
            a.set_state(&deger.to_string().to_variant());
            if let Ok(mut st) = d.try_borrow_mut() {
                st.saydamlik_uygula(deger, true);
            }
        });
        pencere.add_action(&eylem);
    }
    {
        let eylem = gio::SimpleAction::new("wayland-not", None);
        eylem.set_enabled(false);
        pencere.add_action(&eylem);
    }
    {
        let eylem = gio::SimpleAction::new("kapat", None);
        let p = pencere.clone();
        eylem.connect_activate(move |_, _| {
            p.close();
        });
        pencere.add_action(&eylem);
    }

    // Sağ tık menüsü
    {
        let sag_tik = gtk::GestureClick::new();
        sag_tik.set_button(3);
        let pop = popover.clone();
        sag_tik.connect_pressed(move |gesture, _n_press, x, y| {
            gesture.set_state(gtk::EventSequenceState::Claimed);
            pop.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
            pop.popup();
        });
        kap.add_controller(sag_tik);
    }

    // Sol tuş çift tıkı yut (pencere büyümesin)
    {
        let sol_tik = gtk::GestureClick::new();
        sol_tik.set_button(1);
        sol_tik.connect_pressed(|gesture, n_press, _x, _y| {
            if n_press >= 2 {
                gesture.set_state(gtk::EventSequenceState::Claimed);
            }
        });
        kap.add_controller(sol_tik);
    }

    // Sol tuş sürükleme ile pencere taşıma
    {
        let surukle = gtk::GestureDrag::new();
        surukle.set_button(1);
        let tasima_basladi = Rc::new(Cell::new(false));
        {
            let tb = tasima_basladi.clone();
            surukle.connect_drag_begin(move |_, _, _| {
                tb.set(false);
            });
        }
        {
            let tb = tasima_basladi.clone();
            let p = pencere.clone();
            let kap_k = kap.clone();
            let d = durum.clone();
            surukle.connect_drag_update(move |gesture, offset_x, offset_y| {
                if tb.get() || offset_x.hypot(offset_y) < SURUKLEME_ESIGI_PX {
                    return;
                }
                let Some((sx, sy)) = gesture.start_point() else {
                    return;
                };
                let (Some(surface), Some(olay)) = (p.surface(), gesture.current_event()) else {
                    return;
                };
                let (Some(toplevel), Some(cihaz)) =
                    (surface.downcast_ref::<gdk::Toplevel>(), olay.device())
                else {
                    return;
                };
                let (dx, dy) = p.surface_transform();
                let (wx, wy) = kap_k
                    .compute_point(
                        &p,
                        &gtk::graphene::Point::new((sx + offset_x) as f32, (sy + offset_y) as f32),
                    )
                    .map(|pt| (f64::from(pt.x()), f64::from(pt.y())))
                    .unwrap_or((sx + offset_x, sy + offset_y));
                tb.set(true);
                gesture.set_state(gtk::EventSequenceState::Claimed);
                toplevel.begin_move(&cihaz, 1, wx + dx, wy + dy, olay.time());
                if let Ok(mut st) = d.try_borrow_mut() {
                    st.kullanici_tasidi = true;
                    if !demo.etkin() && st.x11.is_some() {
                        st.konum_takibi.baslat();
                    }
                }
            });
        }
        {
            let tb = tasima_basladi;
            surukle.connect_drag_end(move |_, _, _| {
                tb.set(false);
            });
        }
        kap.add_controller(surukle);
    }

    // Klavye kısayolları (Menu / Shift+F10 menü açar, Esc menüyü kapatır)
    {
        let klavye = gtk::EventControllerKey::new();
        let pop = popover.clone();
        klavye.connect_key_pressed(move |_, key, _keycode, state| {
            let menu_tusu = key == gdk::Key::Menu
                || (state.contains(gdk::ModifierType::SHIFT_MASK) && key == gdk::Key::F10);
            if menu_tusu {
                pop.set_pointing_to(None);
                pop.popup();
                return glib::Propagation::Stop;
            }
            if key == gdk::Key::Escape && pop.is_visible() {
                pop.popdown();
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        pencere.add_controller(klavye);
    }

    // Tema (açık / koyu) canlı takibi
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
                st.grafikleri_yenile();
            }
        });
    }

    // `gorunum.yaml` olay tabanlı canlı takip (yoklama yok)
    if let Some(yol) = gorunum_yolu() {
        let dosya = gio::File::for_path(&yol);
        if let Ok(izleyici) = dosya.monitor_file(gio::FileMonitorFlags::NONE, gio::Cancellable::NONE)
        {
            let p_huc = palet.clone();
            let d = durum.clone();
            izleyici.connect_changed(move |_, _, _, olay| {
                let ilgili = matches!(
                    olay,
                    gio::FileMonitorEvent::Changed
                        | gio::FileMonitorEvent::ChangesDoneHint
                        | gio::FileMonitorEvent::Created
                        | gio::FileMonitorEvent::Renamed
                        | gio::FileMonitorEvent::MovedIn
                        | gio::FileMonitorEvent::AttributeChanged
                );
                if !ilgili {
                    return;
                }
                let yeni = gorunum::yukle();
                gorunum::tema_uygula(yeni.tema);
                p_huc.set(yeni.palet);
                if let Ok(st) = d.try_borrow() {
                    st.grafikleri_yenile();
                }
            });
            durum.borrow_mut().gorunum_izleyici = Some(izleyici);
        }
    }

    // X11 map sonrası üstte tutma ve ilk açılış / kayıtlı konum geri yükleme
    {
        let d = durum.clone();
        pencere.connect_map(move |p| {
            let p_k = p.clone();
            let d_k = d.clone();
            glib::idle_add_local_once(move || {
                let Some(surface) = p_k.surface() else {
                    return;
                };
                let Ok(mut st) = d_k.try_borrow_mut() else {
                    return;
                };
                if st.x11.is_none() && x11::x11_mi(&surface) {
                    st.x11 = X11Pencere::baglan(&surface);
                }
                if let Some(ref x11_p) = st.x11 {
                    x11_p.ustte_tut();
                }
                if st.x11.is_some() && !st.ilk_konum_uygulandi {
                    st.ilk_konum_uygulandi = true;
                    let ekranlar = x11::ekran_alanlari(&surface.display());
                    let boyut = (p_k.width().max(1), p_k.height().max(1));
                    if let Some((x, y)) =
                        durum::hedef_konum_hesapla(st.mini_ayar.konum(), boyut, &ekranlar)
                    {
                        if let Some(ref x11_p) = st.x11 {
                            x11_p.konum_ayarla(x, y);
                        }
                    }
                }
            });
        });
    }

    // Kapanış temizliği ve son X11 konumunu kaydetme
    {
        let durdur_kapat = durdur.clone();
        let d = durum.clone();
        let pop = popover.clone();
        pencere.connect_close_request(move |_| {
            durdur_kapat.store(true, Ordering::Relaxed);
            if let Ok(mut st) = d.try_borrow_mut() {
                st.konum_takibi.iptal();
                if !demo.etkin() {
                    if let Some(konum) = st.x11.as_ref().and_then(X11Pencere::konum_oku) {
                        st.mini_ayar.konum_ayarla(Some(konum));
                        durum::mini_ayar_kaydet(st.mini_ayar);
                    }
                }
                st.gorunum_izleyici = None;
            }
            if pop.parent().is_some() {
                pop.unparent();
            }
            glib::Propagation::Proceed
        });
    }
    {
        let durdur_yok = durdur.clone();
        let pop = popover;
        pencere.connect_destroy(move |_| {
            durdur_yok.store(true, Ordering::Relaxed);
            if pop.parent().is_some() {
                pop.unparent();
            }
        });
    }

    // Açılışta `yoklama_ms` büyük seçilmişse ilk paketi gecikmeden göstermek için tek seferlik kontrol
    {
        let d_ilk = durum.clone();
        let durdur_ilk = durdur.clone();
        glib::timeout_add_local_once(Duration::from_millis(ILK_VERI_KONTROL_MS), move || {
            if !durdur_ilk.load(Ordering::Relaxed) {
                olaylari_tuket(&d_ilk, m);
            }
        });
    }

    // Ana döngü yoklaması (ayar.yuzen_gosterge.yoklama_ms aralığıyla)
    {
        let d = durum;
        let durdur_dongu = durdur;
        glib::timeout_add_local(
            Duration::from_millis(ayar.yuzen_gosterge.yoklama_ms),
            move || {
                if durdur_dongu.load(Ordering::Relaxed) {
                    return glib::ControlFlow::Break;
                }
                olaylari_tuket(&d, m);
                glib::ControlFlow::Continue
            },
        );
    }

    pencere.present();
}
