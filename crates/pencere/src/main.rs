#![forbid(unsafe_code)]

mod ajan_yonet;
mod ayar_yaz;
mod ayarlar;
mod baslangic;
mod bicim;
mod disk_sagligi;
mod gecmis;
mod gorunum;
mod grafik;
mod islem;
mod kara_kutu;
mod kenar;
mod konteyner;
mod mini;
mod oyun_durum;
mod oyun_modu;
mod pencere;
mod pil;
mod rapor;
mod renk;
mod robotik_durum;
mod sayfalar;
mod teshis_durum;
mod veri;

use adw::prelude::*;
use gtk::glib;
use ortak::metin::metin;

use crate::veri::DemoKipi;

pub(crate) const UYGULAMA_KIMLIGI: &str = "io.github.azmi580.sysblackbox";
const DEMO_UYGULAMA_KIMLIGI: &str = "io.github.azmi580.sysblackbox.Demo";
const MINI_UYGULAMA_KIMLIGI: &str = "io.github.azmi580.sysblackbox.Mini";
const MINI_DEMO_UYGULAMA_KIMLIGI: &str = "io.github.azmi580.sysblackbox.MiniDemo";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Secenekler {
    pub demo: DemoKipi,
    pub mini: bool,
    pub ayarlar: bool,
    pub baslangic_sayfasi: Option<String>,
}

/// Komut satırı bağımsız değişkenlerinden `--demo`, `--demo-sorun`, `--demo-amd`, `--mini`, `--ayarlar` ve `--sayfa` seçeneklerini ayrıştırır.
pub fn secenekleri_ayristir<I, S>(argumanlar: I) -> Secenekler
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut sonuc = Secenekler::default();
    let mut it = argumanlar.into_iter().skip(1);

    while let Some(arg) = it.next() {
        let s = arg.as_ref();
        if s == "--demo-sorun" {
            sonuc.demo = DemoKipi::Sorun;
        } else if s == "--demo-amd" {
            if !matches!(sonuc.demo, DemoKipi::Sorun) {
                sonuc.demo = DemoKipi::Amd;
            }
        } else if s == "--demo" {
            if matches!(sonuc.demo, DemoKipi::Yok) {
                sonuc.demo = DemoKipi::Normal;
            }
        } else if s == "--mini" {
            sonuc.mini = true;
        } else if s == "--ayarlar" {
            sonuc.ayarlar = true;
        } else if s == "--sayfa" {
            if let Some(deger) = it.next() {
                let temiz = deger.as_ref().trim();
                if !temiz.is_empty() && !temiz.starts_with('-') {
                    sonuc.baslangic_sayfasi = Some(temiz.to_owned());
                }
            }
        } else if let Some(deger) = s.strip_prefix("--sayfa=") {
            let temiz = deger.trim();
            if !temiz.is_empty() {
                sonuc.baslangic_sayfasi = Some(temiz.to_owned());
            }
        }
    }

    sonuc
}

fn main() -> glib::ExitCode {
    let secenekler = secenekleri_ayristir(std::env::args());
    let bizim_gsk_renderer = if secenekler.mini && std::env::var_os("GSK_RENDERER").is_none() {
        // Küçük yüzen pencerede GL bağlamı boşa bellek harcamasın diye Cairo seçilir.
        std::env::set_var("GSK_RENDERER", "cairo");
        true
    } else {
        false
    };

    let dil_secimi = gorunum::dil_yukle();
    let dil = dil_secimi.coz();
    let m = metin(dil);

    let uygulama_kimligi = match (secenekler.mini, secenekler.demo.etkin()) {
        (true, true) => MINI_DEMO_UYGULAMA_KIMLIGI,
        (true, false) => MINI_UYGULAMA_KIMLIGI,
        (false, true) => DEMO_UYGULAMA_KIMLIGI,
        (false, false) => UYGULAMA_KIMLIGI,
    };

    let uygulama = adw::Application::builder()
        .application_id(uygulama_kimligi)
        .build();

    // GApplication'ın özel komut satırı seçeneklerini reddetmesini önler.
    uygulama.add_main_option(
        "demo",
        glib::Char::try_from('\0').unwrap(),
        glib::OptionFlags::NONE,
        glib::OptionArg::None,
        m.cli_demo_aciklama,
        None,
    );
    uygulama.add_main_option(
        "demo-sorun",
        glib::Char::try_from('\0').unwrap(),
        glib::OptionFlags::NONE,
        glib::OptionArg::None,
        m.cli_demo_sorun_aciklama,
        None,
    );
    uygulama.add_main_option(
        "demo-amd",
        glib::Char::try_from('\0').unwrap(),
        glib::OptionFlags::NONE,
        glib::OptionArg::None,
        m.cli_demo_amd_aciklama,
        None,
    );
    uygulama.add_main_option(
        "mini",
        glib::Char::from(0),
        glib::OptionFlags::NONE,
        glib::OptionArg::None,
        m.cli_mini_aciklama,
        None,
    );
    uygulama.add_main_option(
        "ayarlar",
        glib::Char::from(0),
        glib::OptionFlags::NONE,
        glib::OptionArg::None,
        m.cli_ayarlar_aciklama,
        None,
    );
    uygulama.add_main_option(
        "sayfa",
        glib::Char::try_from('\0').unwrap(),
        glib::OptionFlags::NONE,
        glib::OptionArg::String,
        m.cli_sayfa_aciklama,
        Some(m.cli_sayfa_deger),
    );

    uygulama.connect_activate(move |app| {
        if let Some(mevcut) = app.active_window() {
            mevcut.present();
            return;
        }
        pencere::css_yukle();
        if secenekler.mini {
            mini::kur(app, secenekler.demo, dil, bizim_gsk_renderer);
        } else {
            pencere::kur(
                app,
                secenekler.demo,
                dil_secimi,
                dil,
                secenekler.baslangic_sayfasi.as_deref(),
                secenekler.ayarlar,
            );
        }
    });

    let kod = uygulama.run();
    robotik_durum::kapanis_gorevlerini_bekle();
    kod
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn sayfa_ve_demo_secenekleri_ayristirilir() {
        let s1 = secenekleri_ayristir(["sysblackbox", "--sayfa", "disk"]);
        assert_eq!(
            s1,
            Secenekler {
                demo: DemoKipi::Yok,
                mini: false,
                ayarlar: false,
                baslangic_sayfasi: Some("disk".to_owned()),
            }
        );

        let s2 = secenekleri_ayristir(["sysblackbox", "--demo", "--sayfa=islemler"]);
        assert_eq!(
            s2,
            Secenekler {
                demo: DemoKipi::Normal,
                mini: false,
                ayarlar: false,
                baslangic_sayfasi: Some("islemler".to_owned()),
            }
        );

        let s3 = secenekleri_ayristir(["sysblackbox", "--sayfa="]);
        assert_eq!(s3.baslangic_sayfasi, None);

        let s4 = secenekleri_ayristir(["sysblackbox", "--sayfa", "--demo"]);
        assert_eq!(s4.baslangic_sayfasi, None);

        let s5 = secenekleri_ayristir(["sysblackbox", "--demo-sorun"]);
        assert_eq!(
            s5,
            Secenekler {
                demo: DemoKipi::Sorun,
                mini: false,
                ayarlar: false,
                baslangic_sayfasi: None,
            }
        );
        assert!(s5.demo.etkin());

        let s6 = secenekleri_ayristir(["sysblackbox", "--demo-sorun", "--demo", "--sayfa=ozet"]);
        assert_eq!(
            s6,
            Secenekler {
                demo: DemoKipi::Sorun,
                mini: false,
                ayarlar: false,
                baslangic_sayfasi: Some("ozet".to_owned()),
            }
        );
    }

    #[test]
    fn mini_secenekleri_ayristirilir() {
        let s1 = secenekleri_ayristir(["sysblackbox", "--mini"]);
        assert_eq!(
            s1,
            Secenekler {
                demo: DemoKipi::Yok,
                mini: true,
                ayarlar: false,
                baslangic_sayfasi: None,
            }
        );

        let s2 = secenekleri_ayristir(["sysblackbox", "--mini", "--demo"]);
        assert_eq!(
            s2,
            Secenekler {
                demo: DemoKipi::Normal,
                mini: true,
                ayarlar: false,
                baslangic_sayfasi: None,
            }
        );

        let s3 = secenekleri_ayristir(["sysblackbox", "--mini", "--demo-sorun"]);
        assert_eq!(
            s3,
            Secenekler {
                demo: DemoKipi::Sorun,
                mini: true,
                ayarlar: false,
                baslangic_sayfasi: None,
            }
        );

        let s4 = secenekleri_ayristir(["sysblackbox", "--mini", "--sayfa=ozet"]);
        assert_eq!(
            s4,
            Secenekler {
                demo: DemoKipi::Yok,
                mini: true,
                ayarlar: false,
                baslangic_sayfasi: Some("ozet".to_owned()),
            }
        );
    }

    #[test]
    fn ayarlar_secenegi_ayristirilir() {
        let s1 = secenekleri_ayristir(["sysblackbox", "--ayarlar"]);
        assert_eq!(
            s1,
            Secenekler {
                demo: DemoKipi::Yok,
                mini: false,
                ayarlar: true,
                baslangic_sayfasi: None,
            }
        );

        let s2 = secenekleri_ayristir(["sysblackbox", "--demo", "--ayarlar", "--sayfa=ozet"]);
        assert_eq!(
            s2,
            Secenekler {
                demo: DemoKipi::Normal,
                mini: false,
                ayarlar: true,
                baslangic_sayfasi: Some("ozet".to_owned()),
            }
        );
    }

    #[test]
    fn demo_amd_secenegi_ayristirilir() {
        let s1 = secenekleri_ayristir(["sysblackbox", "--demo-amd"]);
        assert_eq!(
            s1,
            Secenekler {
                demo: DemoKipi::Amd,
                mini: false,
                ayarlar: false,
                baslangic_sayfasi: None,
            }
        );
        assert!(s1.demo.etkin());

        let s2 = secenekleri_ayristir(["sysblackbox", "--demo", "--demo-amd", "--mini"]);
        assert_eq!(
            s2,
            Secenekler {
                demo: DemoKipi::Amd,
                mini: true,
                ayarlar: false,
                baslangic_sayfasi: None,
            }
        );

        let s3 = secenekleri_ayristir(["sysblackbox", "--demo-amd", "--demo-sorun"]);
        assert_eq!(s3.demo, DemoKipi::Sorun);
    }
}
