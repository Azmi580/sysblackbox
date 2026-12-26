//! Cairo tabanlı canlı çizgi grafikleri ve bölümlü doluluk çubukları.
//!
//! GTK 4.6 uyumlu `gtk::DrawingArea` + `gtk::cairo::Context` kullanır.

use std::f64::consts::FRAC_PI_2;

use gtk::cairo::{self, Context, LineCap, LineJoin, LinearGradient};
use ortak::metin::Dil;

use crate::bicim::yuzde_tamsayi;
use crate::gecmis::HalkaTampon;
use crate::renk::{Renk, RenkPaleti};

/// Çizgi grafiği çizim seçenekleri.
pub struct CizgiGrafikAyar {
    /// Sabit tavan değeri (`Some(100.0)` yüzde grafikleri için). `None` ise otomatik ölçeklenir.
    pub tavan: Option<f64>,
    /// Otomatik ölçeklemede izin verilen en düşük tavan.
    pub min_tavan: f64,
    /// Yatay ızgara çizgileri gösterilsin mi (büyük grafiklerde `true`).
    pub izgara_goster: bool,
    /// Çizgi altında saydam renk geçişi çizilsin mi.
    pub dolgu_goster: bool,
    /// Çizgi kalınlığı (piksel).
    pub cizgi_kalinligi: f64,
    /// Sol üstte gösterilecek isteğe bağlı eksen etiketi (ör. `%100` veya `120 MB/s`).
    pub tavan_etiketi: Option<String>,
}

impl CizgiGrafikAyar {
    pub fn yuzde_buyuk(dil: Dil) -> Self {
        Self {
            tavan: Some(100.0),
            min_tavan: 100.0,
            izgara_goster: true,
            dolgu_goster: true,
            cizgi_kalinligi: 2.0,
            tavan_etiketi: Some(yuzde_tamsayi(100, dil)),
        }
    }

    pub fn mini_yuzde() -> Self {
        Self {
            tavan: Some(100.0),
            min_tavan: 100.0,
            izgara_goster: false,
            dolgu_goster: true,
            cizgi_kalinligi: 1.5,
            tavan_etiketi: None,
        }
    }

    pub fn mini_otomatik(min_tavan: f64) -> Self {
        Self {
            tavan: None,
            min_tavan,
            izgara_goster: false,
            dolgu_goster: true,
            cizgi_kalinligi: 1.5,
            tavan_etiketi: None,
        }
    }

    pub fn otomatik_buyuk(min_tavan: f64, etiket: Option<String>) -> Self {
        Self {
            tavan: None,
            min_tavan,
            izgara_goster: true,
            dolgu_goster: true,
            cizgi_kalinligi: 2.0,
            tavan_etiketi: etiket,
        }
    }
}

/// Bir veya birden çok `HalkaTampon` serisini sağa yaslı canlı çizgi grafiği olarak çizer.
pub fn cizgi_grafik_ciz(
    cr: &Context,
    genislik: i32,
    yukseklik: i32,
    seriler: &[(&HalkaTampon, Renk)],
    ayar: &CizgiGrafikAyar,
    palet: &RenkPaleti,
) {
    if genislik <= 2 || yukseklik <= 2 {
        return;
    }
    let w = genislik as f64;
    let h = yukseklik as f64;
    let yaricap = if ayar.izgara_goster { 8.0 } else { 4.0 };

    // Arka plan çerçevesi
    yuvarlak_dikdortgen(cr, 0.5, 0.5, w - 1.0, h - 1.0, yaricap);
    cr.set_source_rgba(
        palet.grafik_arka.r,
        palet.grafik_arka.g,
        palet.grafik_arka.b,
        palet.grafik_arka.a,
    );
    let _ = cr.fill_preserve();
    cr.set_source_rgba(palet.izgara.r, palet.izgara.g, palet.izgara.b, palet.izgara.a);
    cr.set_line_width(1.0);
    let _ = cr.stroke();

    // Kırpma alanı (grafik çerçeve dışına taşmasın)
    if cr.save().is_err() {
        return;
    }
    yuvarlak_dikdortgen(cr, 1.0, 1.0, (w - 2.0).max(1.0), (h - 2.0).max(1.0), yaricap);
    cr.clip();

    let ic_ust = if ayar.izgara_goster { 8.0 } else { 3.0 };
    let ic_alt = if ayar.izgara_goster { 8.0 } else { 3.0 };
    let cizim_h = (h - ic_ust - ic_alt).max(1.0);

    // Yatay ızgara çizgileri
    if ayar.izgara_goster {
        cr.set_source_rgba(palet.izgara.r, palet.izgara.g, palet.izgara.b, palet.izgara.a);
        cr.set_line_width(1.0);
        cr.set_dash(&[3.0, 4.0], 0.0);
        for oran in [0.25, 0.5, 0.75] {
            let y = ic_ust + cizim_h * oran;
            cr.move_to(2.0, y);
            cr.line_to(w - 2.0, y);
            let _ = cr.stroke();
        }
        cr.set_dash(&[], 0.0);
    }

    // Tavan hesabı
    let tavan = match ayar.tavan {
        Some(t) if t.is_finite() && t > 0.0 => t,
        _ => {
            let mut en_buyuk = ayar.min_tavan.max(1.0);
            for (tampon, _) in seriler {
                let b = tampon.en_buyuk() as f64;
                if b.is_finite() && b > en_buyuk {
                    en_buyuk = b;
                }
            }
            en_buyuk * 1.1
        }
    };

    // Serileri çiz
    for (tampon, renk) in seriler {
        let n = tampon.uzunluk();
        if n == 0 {
            continue;
        }
        let kap = tampon.kapasite().max(2);
        let adim_x = (w - 2.0) / (kap - 1) as f64;
        let baslangic_indeks = kap.saturating_sub(n);

        let nokta_x = |i: usize| -> f64 { 1.0 + (baslangic_indeks + i) as f64 * adim_x };
        let nokta_y = |v: f32| -> f64 {
            let temiz = if v.is_finite() { v as f64 } else { 0.0 };
            let oran = (temiz / tavan).clamp(0.0, 1.0);
            ic_ust + cizim_h * (1.0 - oran)
        };

        // Dolgu
        if ayar.dolgu_goster && n >= 2 {
            let ilk_x = nokta_x(0);
            let son_x = nokta_x(n - 1);
            let taban_y = h - 1.0;

            cr.new_path();
            for (i, &deger) in tampon.iter().enumerate() {
                let x = nokta_x(i);
                let y = nokta_y(deger);
                if i == 0 {
                    cr.move_to(x, y);
                } else {
                    cr.line_to(x, y);
                }
            }
            cr.line_to(son_x, taban_y);
            cr.line_to(ilk_x, taban_y);
            cr.close_path();

            let gecis = LinearGradient::new(0.0, ic_ust, 0.0, taban_y);
            let ust = renk.alfa(if ayar.izgara_goster { 0.28 } else { 0.24 });
            let alt = renk.alfa(0.02);
            gecis.add_color_stop_rgba(0.0, ust.r, ust.g, ust.b, ust.a);
            gecis.add_color_stop_rgba(1.0, alt.r, alt.g, alt.b, alt.a);
            if cr.set_source(&gecis).is_ok() {
                let _ = cr.fill();
            }
        }

        // Çizgi
        cr.new_path();
        if n == 1 {
            if let Some(&tek) = tampon.iter().next() {
                let y = nokta_y(tek);
                cr.move_to((w - 6.0).max(1.0), y);
                cr.line_to(w - 1.0, y);
            }
        } else {
            for (i, &deger) in tampon.iter().enumerate() {
                let x = nokta_x(i);
                let y = nokta_y(deger);
                if i == 0 {
                    cr.move_to(x, y);
                } else {
                    cr.line_to(x, y);
                }
            }
        }
        cr.set_source_rgba(renk.r, renk.g, renk.b, renk.a);
        cr.set_line_width(ayar.cizgi_kalinligi);
        cr.set_line_join(LineJoin::Round);
        cr.set_line_cap(LineCap::Round);
        let _ = cr.stroke();
    }

    // Sol üst tavan etiketi
    if let Some(ref etiket) = ayar.tavan_etiketi {
        cr.set_source_rgba(
            palet.yazi_soluk.r,
            palet.yazi_soluk.g,
            palet.yazi_soluk.b,
            palet.yazi_soluk.a,
        );
        cr.select_font_face("Sans", cairo::FontSlant::Normal, cairo::FontWeight::Normal);
        cr.set_font_size(10.5);
        cr.move_to(8.0, 16.0);
        let _ = cr.show_text(etiket);
    }

    let _ = cr.restore();
}

/// Yuvarlatılmış yatay bölümlü doluluk çubuğu çizer.
///
/// `bolumler` içindeki her eleman `(oran, renk)` çiftidir (`oran` 0.0..=1.0).
pub fn bolumlu_cubuk_ciz(
    cr: &Context,
    genislik: i32,
    yukseklik: i32,
    bolumler: &[(f64, Renk)],
    arka: Renk,
) {
    if genislik <= 2 || yukseklik <= 2 {
        return;
    }
    let w = genislik as f64;
    let h = yukseklik as f64;
    let r = (h / 2.0).min(6.0);

    if cr.save().is_err() {
        return;
    }
    yuvarlak_dikdortgen(cr, 0.0, 0.0, w, h, r);
    cr.clip();

    // Arka plan
    cr.set_source_rgba(arka.r, arka.g, arka.b, arka.a);
    cr.rectangle(0.0, 0.0, w, h);
    let _ = cr.fill();

    // Bölümler
    let mut x = 0.0;
    for &(oran, renk) in bolumler {
        if !oran.is_finite() || oran <= 0.0 {
            continue;
        }
        let kalan = (w - x).max(0.0);
        let parca_w = (w * oran.clamp(0.0, 1.0)).min(kalan);
        if parca_w < 0.5 {
            continue;
        }
        cr.set_source_rgba(renk.r, renk.g, renk.b, renk.a);
        cr.rectangle(x, 0.0, parca_w, h);
        let _ = cr.fill();
        x += parca_w;
    }

    let _ = cr.restore();
}

fn yuvarlak_dikdortgen(cr: &Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -FRAC_PI_2, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, FRAC_PI_2);
    cr.arc(x + r, y + h - r, r, FRAC_PI_2, std::f64::consts::PI);
    cr.arc(x + r, y + r, r, std::f64::consts::PI, 3.0 * FRAC_PI_2);
    cr.close_path();
}
