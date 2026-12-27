//! Karşılaştırma kipi biçimleme yardımcıları ve ölçüm/program satır kurucuları.

use adw::prelude::*;
use gtk::pango;

use ortak::kayit::{Deger, Kayit, ProgramFarki};
use ortak::metin::{doldur, Dil, Metin};

use crate::bicim::{bayt, hiz, ondalik, sicaklik, sure, yuzde_ondalik, yuzde_tam};
use crate::kara_kutu::karsilastirma::{BelirginFark, FarkOlcusu};

pub fn sure_veya_yok(ms: u64, dil: Dil, m: &'static Metin) -> String {
    if ms == 0 {
        m.kars_yok_kayit.to_owned()
    } else {
        sure((ms / 1000).max(1), dil)
    }
}

pub fn belirgin_yon(
    farklar: &[BelirginFark],
    eslesir: impl Fn(&FarkOlcusu) -> bool,
) -> Option<bool> {
    farklar.iter().find(|f| eslesir(&f.olcu)).map(|f| f.artti)
}

pub fn fark_cumlesi(fark: &BelirginFark, dil: Dil, m: &'static Metin) -> String {
    let (ad, eski, yeni) = match &fark.olcu {
        FarkOlcusu::Cpu => (
            m.kars_cpu_ad.to_owned(),
            yuzde_tam(fark.birinci as f32, dil),
            yuzde_tam(fark.ikinci as f32, dil),
        ),
        FarkOlcusu::Gpu { ad, coklu, .. } => {
            let baslik = if *coklu {
                doldur(m.kars_gpu_kart_ad, &[("kart", ad)])
            } else {
                m.kars_gpu_ad.to_owned()
            };
            (
                baslik,
                yuzde_tam(fark.birinci as f32, dil),
                yuzde_tam(fark.ikinci as f32, dil),
            )
        }
        FarkOlcusu::Bellek => (
            m.kars_bellek_ad.to_owned(),
            yuzde_tam(fark.birinci as f32, dil),
            yuzde_tam(fark.ikinci as f32, dil),
        ),
        FarkOlcusu::CpuSicaklik => (
            m.kars_cpu_sicaklik_ad.to_owned(),
            sicaklik(fark.birinci as f32),
            sicaklik(fark.ikinci as f32),
        ),
        FarkOlcusu::GpuSicaklik { ad, coklu, .. } => {
            let baslik = if *coklu {
                doldur(m.kars_gpu_kart_sicaklik_ad, &[("kart", ad)])
            } else {
                m.kars_gpu_sicaklik_ad.to_owned()
            };
            (
                baslik,
                sicaklik(fark.birinci as f32),
                sicaklik(fark.ikinci as f32),
            )
        }
        FarkOlcusu::DiskOkuma => (
            m.kars_disk_okuma_ad.to_owned(),
            hiz(fark.birinci.max(0.0) as u64, dil),
            hiz(fark.ikinci.max(0.0) as u64, dil),
        ),
        FarkOlcusu::DiskYazma => (
            m.kars_disk_yazma_ad.to_owned(),
            hiz(fark.birinci.max(0.0) as u64, dil),
            hiz(fark.ikinci.max(0.0) as u64, dil),
        ),
    };
    let sablon = if fark.artti {
        m.kars_artti
    } else {
        m.kars_azaldi
    };
    doldur(sablon, &[("ad", &ad), ("eski", &eski), ("yeni", &yeni)])
}

pub fn gpu_anahtarlari_birlestir(a: Option<&Kayit>, b: Option<&Kayit>) -> Vec<(usize, String)> {
    let mut liste: Vec<(usize, String)> = Vec::new();
    for kayit in [a, b].into_iter().flatten() {
        let mut sayac: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
        for g in &kayit.gpular {
            let sira = *sayac
                .entry(g.ad.as_str())
                .and_modify(|n| *n += 1)
                .or_insert(0);
            if !liste.iter().any(|(s, ad)| *s == sira && *ad == g.ad) {
                liste.push((sira, g.ad.clone()));
            }
        }
    }
    liste
}

pub fn olcum_satiri(
    ad: &str,
    eski_ad: &str,
    yeni_ad: &str,
    eski: Option<&str>,
    yeni: Option<&str>,
    fark_yazi: &str,
    vurgulu: Option<bool>,
) -> gtk::Box {
    let satir = gtk::Box::new(gtk::Orientation::Vertical, 4);

    let ust = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let ad_et = gtk::Label::new(None);
    ad_et.set_text(ad);
    ad_et.set_xalign(0.0);
    ad_et.set_hexpand(true);
    ad_et.set_ellipsize(pango::EllipsizeMode::End);
    ad_et.add_css_class("kenar-baslik");

    let fark_et = gtk::Label::new(None);
    fark_et.set_text(fark_yazi);
    fark_et.set_xalign(1.0);
    fark_et.add_css_class("sayisal");
    match vurgulu {
        Some(true) => fark_et.add_css_class("durum-uyari"),
        Some(false) => fark_et.add_css_class("durum-normal"),
        None => fark_et.add_css_class("soluk-yazi"),
    }

    ust.append(&ad_et);
    ust.append(&fark_et);
    satir.append(&ust);

    let alt = gtk::FlowBox::new();
    alt.set_selection_mode(gtk::SelectionMode::None);
    alt.set_homogeneous(true);
    alt.set_column_spacing(16);
    alt.set_row_spacing(2);
    alt.set_min_children_per_line(1);
    alt.set_max_children_per_line(2);

    let eski_et = gtk::Label::new(None);
    eski_et.set_text(&format!("{eski_ad}: {}", eski.unwrap_or("—")));
    eski_et.set_xalign(0.0);
    eski_et.set_hexpand(true);
    eski_et.set_wrap(true);
    eski_et.add_css_class("soluk-yazi");
    eski_et.add_css_class("sayisal");

    let yeni_et = gtk::Label::new(None);
    yeni_et.set_text(&format!("{yeni_ad}: {}", yeni.unwrap_or("—")));
    yeni_et.set_xalign(0.0);
    yeni_et.set_hexpand(true);
    yeni_et.set_wrap(true);
    yeni_et.add_css_class("sayisal");

    alt.insert(&eski_et, -1);
    alt.insert(&yeni_et, -1);
    satir.append(&alt);
    satir
}

pub fn program_fark_satiri(p: &ProgramFarki, dil: Dil, m: &'static Metin) -> gtk::Box {
    let satir = gtk::Box::new(gtk::Orientation::Vertical, 4);

    let ust = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let ad_et = gtk::Label::new(None);
    ad_et.set_text(&p.ad);
    ad_et.set_xalign(0.0);
    ad_et.set_hexpand(true);
    ad_et.set_ellipsize(pango::EllipsizeMode::End);
    ad_et.add_css_class("kenar-baslik");

    let cpu_fark = puan_fark_yazi(
        p.birinci.as_ref().map(|x| x.cpu.ort),
        p.ikinci.as_ref().map(|x| x.cpu.ort),
        dil,
        m,
        true,
    );
    let fark_et = gtk::Label::new(None);
    fark_et.set_text(&cpu_fark);
    fark_et.set_xalign(1.0);
    fark_et.add_css_class("sayisal");
    fark_et.add_css_class("soluk-yazi");

    ust.append(&ad_et);
    ust.append(&fark_et);
    satir.append(&ust);

    let alt = gtk::FlowBox::new();
    alt.set_selection_mode(gtk::SelectionMode::None);
    alt.set_homogeneous(true);
    alt.set_column_spacing(16);
    alt.set_row_spacing(2);
    alt.set_min_children_per_line(1);
    alt.set_max_children_per_line(2);

    let cpu_e = p
        .birinci
        .as_ref()
        .map(|x| yuzde_ondalik(x.cpu.ort as f32, dil))
        .unwrap_or_else(|| "—".to_owned());
    let cpu_y = p
        .ikinci
        .as_ref()
        .map(|x| yuzde_ondalik(x.cpu.ort as f32, dil))
        .unwrap_or_else(|| "—".to_owned());
    let cpu_et = gtk::Label::new(None);
    cpu_et.set_text(&format!(
        "{}: {}",
        m.islem_sutun_cpu,
        doldur(m.kars_program_satir, &[("eski", &cpu_e), ("yeni", &cpu_y)])
    ));
    cpu_et.set_xalign(0.0);
    cpu_et.set_hexpand(true);
    cpu_et.set_wrap(true);
    cpu_et.add_css_class("soluk-yazi");
    cpu_et.add_css_class("sayisal");

    let ram_e = p
        .birinci
        .as_ref()
        .map(|x| bayt(x.ram.ort.max(0.0) as u64, dil))
        .unwrap_or_else(|| "—".to_owned());
    let ram_y = p
        .ikinci
        .as_ref()
        .map(|x| bayt(x.ram.ort.max(0.0) as u64, dil))
        .unwrap_or_else(|| "—".to_owned());
    let ram_et = gtk::Label::new(None);
    ram_et.set_text(&format!(
        "{}: {}",
        m.islem_sutun_ram,
        doldur(m.kars_program_satir, &[("eski", &ram_e), ("yeni", &ram_y)])
    ));
    ram_et.set_xalign(0.0);
    ram_et.set_hexpand(true);
    ram_et.set_wrap(true);
    ram_et.add_css_class("soluk-yazi");
    ram_et.add_css_class("sayisal");

    alt.insert(&cpu_et, -1);
    alt.insert(&ram_et, -1);
    satir.append(&alt);
    satir
}

pub fn ort_tepe_yuzde_yazi(d: Deger, dil: Dil, m: &'static Metin) -> String {
    let o = yuzde_tam(d.ort as f32, dil);
    let t = yuzde_tam(d.tepe as f32, dil);
    doldur(m.gecmis_ort_tepe, &[("ort", &o), ("tepe", &t)])
}

pub fn ort_tepe_sicaklik_yazi(d: Deger, m: &'static Metin) -> String {
    let o = sicaklik(d.ort as f32);
    let t = sicaklik(d.tepe as f32);
    doldur(m.gecmis_ort_tepe, &[("ort", &o), ("tepe", &t)])
}

pub fn ort_tepe_hiz_yazi(d: Deger, dil: Dil, m: &'static Metin) -> String {
    let o = hiz(d.ort.max(0.0) as u64, dil);
    let t = hiz(d.tepe.max(0.0) as u64, dil);
    doldur(m.gecmis_ort_tepe, &[("ort", &o), ("tepe", &t)])
}

pub fn ort_tepe_bayt_yazi(d: Deger, dil: Dil, m: &'static Metin) -> String {
    let o = bayt(d.ort.max(0.0) as u64, dil);
    let t = bayt(d.tepe.max(0.0) as u64, dil);
    doldur(m.gecmis_ort_tepe, &[("ort", &o), ("tepe", &t)])
}

fn isaret(fark: f64, esik: f64) -> &'static str {
    if fark > esik {
        "+"
    } else if fark < -esik {
        "-"
    } else {
        ""
    }
}

/// Yüzde ölçüm farkını yanıltıcı `+%` yerine puan farkı olarak biçimler (`+28 puan` / `+28 pts`).
pub fn puan_fark_yazi(
    eski: Option<f64>,
    yeni: Option<f64>,
    dil: Dil,
    m: &'static Metin,
    ondalikli: bool,
) -> String {
    let (Some(a), Some(b)) = (eski, yeni) else {
        return "—".to_owned();
    };
    if !a.is_finite() || !b.is_finite() {
        return "—".to_owned();
    }
    let fark = b - a;
    if ondalikli {
        let on = isaret(fark, 0.05);
        let sayi = ondalik(fark.abs(), 1, dil);
        format!("{on}{sayi} {}", m.kars_puan_birim)
    } else {
        let yuvarli = fark.round() as i32;
        let on = if yuvarli > 0 {
            "+"
        } else if yuvarli < 0 {
            "-"
        } else {
            ""
        };
        format!("{on}{} {}", yuvarli.unsigned_abs(), m.kars_puan_birim)
    }
}

pub fn sicaklik_fark_yazi(eski: Option<f64>, yeni: Option<f64>) -> String {
    let (Some(a), Some(b)) = (eski, yeni) else {
        return "—".to_owned();
    };
    if !a.is_finite() || !b.is_finite() {
        return "—".to_owned();
    }
    let yuvarli = (b - a).round() as i32;
    let on = if yuvarli > 0 {
        "+"
    } else if yuvarli < 0 {
        "-"
    } else {
        ""
    };
    format!("{on}{}°C", yuvarli.unsigned_abs())
}

pub fn hiz_fark_yazi(eski: Option<f64>, yeni: Option<f64>, dil: Dil) -> String {
    let (Some(a), Some(b)) = (eski, yeni) else {
        return "—".to_owned();
    };
    if !a.is_finite() || !b.is_finite() {
        return "—".to_owned();
    }
    let fark = b - a;
    let on = isaret(fark, 0.5);
    format!("{on}{}", hiz(fark.abs() as u64, dil))
}

pub fn bayt_fark_yazi(eski: Option<f64>, yeni: Option<f64>, dil: Dil) -> String {
    let (Some(a), Some(b)) = (eski, yeni) else {
        return "—".to_owned();
    };
    if !a.is_finite() || !b.is_finite() {
        return "—".to_owned();
    }
    let fark = b - a;
    let on = isaret(fark, 0.5);
    format!("{on}{}", bayt(fark.abs() as u64, dil))
}
