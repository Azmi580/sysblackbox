//! Geçmiş sayfasındaki grafik başlıkları ve yerel zaman damgası biçimleme yardımcıları.

use adw::prelude::*;
use gtk::{glib, pango};

use ortak::kayit::Kayit;
use ortak::metin::{doldur, Dil, Metin};

use crate::bicim::{hiz, sicaklik, yuzde_tam};
use crate::kara_kutu::Aralik;
use crate::sayfalar::{kart_kutusu, MetrikBlok};

/// İki veya üç düğmeli bağlı (`linked`) seçim çubuğu oluşturur; 360 px genişliğe sığar.
pub fn bagli_secim_cubugu<T: Copy + PartialEq>(
    secenekler: &[(T, &str)],
    varsayilan: T,
) -> (gtk::Box, Vec<(T, gtk::ToggleButton)>) {
    let kutu = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    kutu.add_css_class("linked");
    kutu.set_homogeneous(true);
    kutu.set_hexpand(true);

    let mut ilk: Option<gtk::ToggleButton> = None;
    let mut dugmeler = Vec::with_capacity(secenekler.len());
    for &(deger, etiket) in secenekler {
        let dugme = gtk::ToggleButton::new();
        let yazi = gtk::Label::new(None);
        yazi.set_text(etiket);
        yazi.set_ellipsize(pango::EllipsizeMode::End);
        yazi.set_xalign(0.5);
        dugme.set_child(Some(&yazi));
        dugme.set_hexpand(true);
        if let Some(ref grup) = ilk {
            dugme.set_group(Some(grup));
        } else {
            ilk = Some(dugme.clone());
        }
        dugme.set_active(deger == varsayilan);
        kutu.append(&dugme);
        dugmeler.push((deger, dugme));
    }
    (kutu, dugmeler)
}

/// Kayıt ayardan kapalıyken eski kayıtlar gösteriliyorsa üstte çıkan sakin uyarı kutusu.
pub fn kapali_not_kutusu(m: &'static Metin) -> gtk::Box {
    let kutu = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    kutu.add_css_class("kisitlama-kutu");
    kutu.set_visible(false);
    let etiket = gtk::Label::new(None);
    etiket.set_text(m.gecmis_kapali_notu);
    etiket.set_xalign(0.0);
    etiket.set_wrap(true);
    etiket.set_hexpand(true);
    kutu.append(&etiket);
    kutu
}

/// Zaman çizgisi üst sonuç kartının bileşenlerini kurar.
pub fn sonuc_karti_kur(
    m: &'static Metin,
) -> (
    gtk::Box,
    MetrikBlok,
    MetrikBlok,
    MetrikBlok,
    MetrikBlok,
    gtk::Button,
) {
    let kart = kart_kutusu(None);
    let akis = gtk::FlowBox::new();
    akis.set_selection_mode(gtk::SelectionMode::None);
    akis.set_homogeneous(false);
    akis.set_column_spacing(20);
    akis.set_row_spacing(10);
    akis.set_min_children_per_line(1);
    akis.set_max_children_per_line(4);

    let sure_blok = MetrikBlok::yeni(m.gecmis_ozet_sure);
    let cpu_blok = MetrikBlok::yeni(m.gecmis_ozet_cpu);
    let bellek_blok = MetrikBlok::yeni(m.gecmis_ozet_bellek);
    let sicaklik_blok = MetrikBlok::yeni(m.gecmis_ozet_en_yuksek_sicaklik);

    akis.insert(&sure_blok.kutu, -1);
    akis.insert(&cpu_blok.kutu, -1);
    akis.insert(&bellek_blok.kutu, -1);
    akis.insert(&sicaklik_blok.kutu, -1);
    kart.append(&akis);

    let eylem_satir = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let en_yogun_dugme = gtk::Button::with_label(m.gecmis_en_yogun_dugme);
    en_yogun_dugme.set_sensitive(false);
    eylem_satir.append(&en_yogun_dugme);
    kart.append(&eylem_satir);

    (
        kart,
        sure_blok,
        cpu_blok,
        bellek_blok,
        sicaklik_blok,
        en_yogun_dugme,
    )
}

/// Sayfanın en altındaki "Kaydı temizle" kartını kurar (360 px'te taşmaz).
pub fn sil_karti_kur(m: &'static Metin) -> (gtk::Box, gtk::Button) {
    let kart = kart_kutusu(Some(m.gecmis_sil_baslik));
    let aciklama = gtk::Label::new(None);
    aciklama.set_text(m.gecmis_sil_aciklama);
    aciklama.set_xalign(0.0);
    aciklama.set_wrap(true);
    aciklama.add_css_class("soluk-yazi");

    let dugme = gtk::Button::with_label(m.gecmis_sil_dugme);
    dugme.add_css_class("destructive-action");
    dugme.set_halign(gtk::Align::Start);

    kart.append(&aciklama);
    kart.append(&dugme);
    kart.set_visible(false);
    (kart, dugme)
}

pub fn ort_tepe_yuzde(ort: f64, tepe: f64, dil: Dil, m: &'static Metin) -> String {
    let o = yuzde_tam(ort as f32, dil);
    let t = yuzde_tam(tepe as f32, dil);
    doldur(m.gecmis_ort_tepe, &[("ort", &o), ("tepe", &t)])
}

fn gpu_etiketi(ad: &str, sira: usize) -> String {
    let temiz = ad.trim();
    if temiz.is_empty() {
        format!("GPU {}", sira + 1)
    } else {
        temiz.to_owned()
    }
}

pub fn gpu_baslik_yazi(k: &Kayit, ozet_kipi: bool, dil: Dil, m: &'static Metin) -> String {
    let coklu = k.gpular.len() > 1;
    let parcalar: Vec<String> = k
        .gpular
        .iter()
        .enumerate()
        .filter_map(|(i, g)| {
            let d = g.kullanim?;
            let deger = if ozet_kipi {
                if coklu {
                    format!(
                        "{}/{}",
                        yuzde_tam(d.ort as f32, dil),
                        yuzde_tam(d.tepe as f32, dil)
                    )
                } else {
                    ort_tepe_yuzde(d.ort, d.tepe, dil, m)
                }
            } else {
                yuzde_tam(d.ort as f32, dil)
            };
            if coklu {
                Some(format!("{} {deger}", gpu_etiketi(&g.ad, i)))
            } else {
                Some(deger)
            }
        })
        .collect();

    if parcalar.is_empty() {
        "—".to_owned()
    } else {
        parcalar.join(" · ")
    }
}

pub fn sicaklik_baslik_yazi(k: &Kayit, ozet_kipi: bool) -> String {
    let mut parcalar = Vec::new();
    if let Some(c) = k.cpu_sicaklik_c {
        let s = if ozet_kipi {
            format!("CPU {}/{}", sicaklik(c.ort as f32), sicaklik(c.tepe as f32))
        } else {
            format!("CPU {}", sicaklik(c.tepe as f32))
        };
        parcalar.push(s);
    }
    let coklu_gpu = k.gpular.len() > 1;
    for (i, g) in k.gpular.iter().enumerate() {
        if let Some(c) = g.sicaklik_c {
            let etiket = if coklu_gpu {
                gpu_etiketi(&g.ad, i)
            } else {
                "GPU".to_owned()
            };
            let s = if ozet_kipi {
                format!(
                    "{etiket} {}/{}",
                    sicaklik(c.ort as f32),
                    sicaklik(c.tepe as f32)
                )
            } else {
                format!("{etiket} {}", sicaklik(c.tepe as f32))
            };
            parcalar.push(s);
        }
    }
    if parcalar.is_empty() {
        "—".to_owned()
    } else {
        parcalar.join(" · ")
    }
}

pub fn disk_baslik_yazi(k: &Kayit, dil: Dil, m: &'static Metin) -> String {
    if k.disk_okuma_sn.is_none() && k.disk_yazma_sn.is_none() {
        return "—".to_owned();
    }
    let okuma = k
        .disk_okuma_sn
        .map(|d| hiz(d.ort.max(0.0) as u64, dil))
        .unwrap_or_else(|| "—".to_owned());
    let yazma = k
        .disk_yazma_sn
        .map(|d| hiz(d.ort.max(0.0) as u64, dil))
        .unwrap_or_else(|| "—".to_owned());
    doldur(
        m.gecmis_an_okuma_yazma,
        &[("okuma", &okuma), ("yazma", &yazma)],
    )
}

pub fn ag_baslik_yazi(k: &Kayit, dil: Dil) -> String {
    if k.ag_indirme_sn.is_none() && k.ag_yukleme_sn.is_none() {
        return "—".to_owned();
    }
    let ind = k
        .ag_indirme_sn
        .map(|d| hiz(d.ort.max(0.0) as u64, dil))
        .unwrap_or_else(|| "—".to_owned());
    let yuk = k
        .ag_yukleme_sn
        .map(|d| hiz(d.ort.max(0.0) as u64, dil))
        .unwrap_or_else(|| "—".to_owned());
    format!("↓ {ind} · ↑ {yuk}")
}

/// Yerel saatle zaman ekseni etiketi (`Saat1`/`Saat24`: `SS:DD`, `Gun30`: gün + kısa ay).
pub fn eksen_zamani_bicimle(zaman_ms: u64, aralik: Aralik, dil: Dil, m: &'static Metin) -> String {
    let sn = (zaman_ms / 1000) as i64;
    let Ok(dt) = glib::DateTime::from_unix_local(sn) else {
        return "—".to_owned();
    };
    match aralik {
        Aralik::Saat1 | Aralik::Saat24 => format!("{:02}:{:02}", dt.hour(), dt.minute()),
        Aralik::Gun30 => {
            let ay_indeks = (dt.month() - 1).clamp(0, 11) as usize;
            let ay_adi = m.gecmis_aylar.split(',').nth(ay_indeks).unwrap_or("");
            match dil {
                Dil::Tr => format!("{} {ay_adi}", dt.day_of_month()),
                Dil::En => format!("{ay_adi} {}", dt.day_of_month()),
            }
        }
    }
}

/// Yerel saatle tam tarih ve saat (`12 Ara 14:35:10` / `Dec 12 14:35:10`).
pub fn tam_zaman_bicimle(zaman_ms: u64, dil: Dil, m: &'static Metin) -> String {
    let sn = (zaman_ms / 1000) as i64;
    let Ok(dt) = glib::DateTime::from_unix_local(sn) else {
        return "—".to_owned();
    };
    let ay_indeks = (dt.month() - 1).clamp(0, 11) as usize;
    let ay_adi = m.gecmis_aylar.split(',').nth(ay_indeks).unwrap_or("");
    let saat = format!("{:02}:{:02}:{:02}", dt.hour(), dt.minute(), dt.second());
    match dil {
        Dil::Tr => format!("{} {ay_adi} {saat}", dt.day_of_month()),
        Dil::En => format!("{ay_adi} {} {saat}", dt.day_of_month()),
    }
}

/// Yerel saatle `SS:DD:SS`.
pub fn saat_dakika_saniye_bicimle(zaman_ms: u64) -> String {
    let sn = (zaman_ms / 1000) as i64;
    let Ok(dt) = glib::DateTime::from_unix_local(sn) else {
        return "—".to_owned();
    };
    format!("{:02}:{:02}:{:02}", dt.hour(), dt.minute(), dt.second())
}
