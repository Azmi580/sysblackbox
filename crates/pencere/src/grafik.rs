//! Cairo tabanlı canlı çizgi grafikleri ve bölümlü doluluk çubukları.
//!
//! GTK 4.6 uyumlu `gtk::DrawingArea` + `gtk::cairo::Context` kullanır.

use std::f64::consts::FRAC_PI_2;

use gtk::cairo::{self, Context, LineCap, LineJoin, LinearGradient};
use ortak::metin::Dil;

use crate::bicim::yuzde_tamsayi;
use crate::gecmis::HalkaTampon;
use crate::kara_kutu::ZamanNoktasi;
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

    if !cerceve_ve_kirpma_hazirla(cr, w, h, yaricap, palet) {
        return;
    }

    let ic_ust = if ayar.izgara_goster { 8.0 } else { 3.0 };
    let ic_alt = if ayar.izgara_goster { 8.0 } else { 3.0 };
    let cizim_h = (h - ic_ust - ic_alt).max(1.0);

    if ayar.izgara_goster {
        yatay_izgara_ciz(cr, w, ic_ust, cizim_h, palet);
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

    // Serileri çiz (`None` öğeleri boşluk bırakır; sıfır çizilmez ve boşluk üzerinden çizgi çekilmez)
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

        let mut parcalar: Vec<Vec<(usize, f32)>> = Vec::new();
        let mut aktif: Vec<(usize, f32)> = Vec::new();
        for (i, &deger) in tampon.iter_secenek().enumerate() {
            match deger {
                Some(v) => aktif.push((i, v)),
                None => {
                    if !aktif.is_empty() {
                        parcalar.push(std::mem::take(&mut aktif));
                    }
                }
            }
        }
        if !aktif.is_empty() {
            parcalar.push(aktif);
        }

        for parca in &parcalar {
            // Dolgu
            if ayar.dolgu_goster && parca.len() >= 2 {
                let ilk_x = nokta_x(parca[0].0);
                let son_x = nokta_x(parca[parca.len() - 1].0);
                let taban_y = h - 1.0;

                cr.new_path();
                for (k, &(i, deger)) in parca.iter().enumerate() {
                    let x = nokta_x(i);
                    let y = nokta_y(deger);
                    if k == 0 {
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
            if parca.len() == 1 {
                let (i, tek) = parca[0];
                let x = nokta_x(i);
                let y = nokta_y(tek);
                if n == 1 {
                    cr.move_to((w - 6.0).max(1.0), y);
                    cr.line_to(w - 1.0, y);
                } else {
                    cr.move_to((x - 1.5).max(1.0), y);
                    cr.line_to((x + 1.5).min(w - 1.0), y);
                }
            } else {
                for (k, &(i, deger)) in parca.iter().enumerate() {
                    let x = nokta_x(i);
                    let y = nokta_y(deger);
                    if k == 0 {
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
    }

    // Sol üst tavan etiketi
    if let Some(ref etiket) = ayar.tavan_etiketi {
        tavan_etiketi_ciz(cr, etiket, palet);
    }

    let _ = cr.restore();
}

/// Zaman eksenli grafikte çizilecek tek bir seri (boşluklarda bölünmüş parçalar).
pub struct ZamanSerisi<'a> {
    pub parcalar: &'a [Vec<ZamanNoktasi>],
    pub renk: Renk,
    pub tepe_goster: bool,
}

/// Zaman eksenli geçmiş grafiği çizim seçenekleri.
pub struct ZamanGrafikAyar {
    pub bas_ms: u64,
    pub son_ms: u64,
    pub tavan: Option<f64>,
    pub min_tavan: f64,
    pub tavan_etiketi: Option<String>,
    pub secilen_ms: Option<u64>,
}

/// Boşlukları koruyarak zaman eksenli geçmiş grafiği çizer.
///
/// Görsel dil `cizgi_grafik_ciz` ile aynıdır: aynı çerçeve, ızgara, saydam dolgu,
/// 2 px çizgi ve tavan etiketi. Seyreltilmiş veride tepe değer aynı renkte silik
/// ince bant/çizgi olarak eklenir.
pub fn zaman_grafik_ciz(
    cr: &Context,
    genislik: i32,
    yukseklik: i32,
    seriler: &[ZamanSerisi<'_>],
    ayar: &ZamanGrafikAyar,
    palet: &RenkPaleti,
) {
    if genislik <= 2 || yukseklik <= 2 {
        return;
    }
    let w = genislik as f64;
    let h = yukseklik as f64;
    if !cerceve_ve_kirpma_hazirla(cr, w, h, 8.0, palet) {
        return;
    }

    let ic_ust = 8.0;
    let ic_alt = 8.0;
    let cizim_h = (h - ic_ust - ic_alt).max(1.0);
    yatay_izgara_ciz(cr, w, ic_ust, cizim_h, palet);

    let tavan = match ayar.tavan {
        Some(t) if t.is_finite() && t > 0.0 => t,
        _ => {
            let mut en_buyuk = ayar.min_tavan.max(1.0);
            for seri in seriler {
                for parca in seri.parcalar {
                    for n in parca {
                        let d = if seri.tepe_goster { n.tepe } else { n.ort };
                        if d.is_finite() && d > en_buyuk {
                            en_buyuk = d;
                        }
                    }
                }
            }
            en_buyuk * 1.1
        }
    };

    let sure = ayar.son_ms.saturating_sub(ayar.bas_ms).max(1) as f64;
    let x_konum = |zaman_ms: u64| -> f64 {
        let oran = (zaman_ms.saturating_sub(ayar.bas_ms) as f64 / sure).clamp(0.0, 1.0);
        1.0 + oran * (w - 2.0)
    };
    let y_konum = |v: f64| -> f64 {
        let temiz = if v.is_finite() { v } else { 0.0 };
        let oran = (temiz / tavan).clamp(0.0, 1.0);
        ic_ust + cizim_h * (1.0 - oran)
    };
    let taban_y = h - 1.0;

    for seri in seriler {
        let renk = seri.renk;
        for parca in seri.parcalar {
            if parca.is_empty() {
                continue;
            }
            if parca.len() == 1 {
                let n = parca[0];
                let x = x_konum(n.zaman_ms);
                let y_ort = y_konum(n.ort);
                if seri.tepe_goster && n.tepe > n.ort {
                    let y_tepe = y_konum(n.tepe);
                    cr.set_source_rgba(renk.r, renk.g, renk.b, 0.42);
                    cr.set_line_width(1.2);
                    cr.move_to(x, y_ort);
                    cr.line_to(x, y_tepe);
                    let _ = cr.stroke();
                }
                cr.set_source_rgba(renk.r, renk.g, renk.b, renk.a);
                cr.arc(x, y_ort, 2.5, 0.0, std::f64::consts::TAU);
                let _ = cr.fill();
                continue;
            }

            // Tepe bandı ve silik tepe çizgisi (seyreltilmiş veride tepeyi görünür kılar)
            if seri.tepe_goster {
                cr.new_path();
                for (i, n) in parca.iter().enumerate() {
                    let x = x_konum(n.zaman_ms);
                    let y = y_konum(n.tepe);
                    if i == 0 {
                        cr.move_to(x, y);
                    } else {
                        cr.line_to(x, y);
                    }
                }
                for n in parca.iter().rev() {
                    cr.line_to(x_konum(n.zaman_ms), y_konum(n.ort));
                }
                cr.close_path();
                cr.set_source_rgba(renk.r, renk.g, renk.b, 0.14);
                let _ = cr.fill();

                cr.new_path();
                for (i, n) in parca.iter().enumerate() {
                    let x = x_konum(n.zaman_ms);
                    let y = y_konum(n.tepe);
                    if i == 0 {
                        cr.move_to(x, y);
                    } else {
                        cr.line_to(x, y);
                    }
                }
                cr.set_source_rgba(renk.r, renk.g, renk.b, 0.36);
                cr.set_line_width(1.0);
                cr.set_line_join(LineJoin::Round);
                let _ = cr.stroke();
            }

            // Ortalama altı saydam dolgu geçişi
            let ilk_x = x_konum(parca[0].zaman_ms);
            let son_x = x_konum(parca[parca.len() - 1].zaman_ms);
            cr.new_path();
            for (i, n) in parca.iter().enumerate() {
                let x = x_konum(n.zaman_ms);
                let y = y_konum(n.ort);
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
            let ust = renk.alfa(0.28);
            let alt = renk.alfa(0.02);
            gecis.add_color_stop_rgba(0.0, ust.r, ust.g, ust.b, ust.a);
            gecis.add_color_stop_rgba(1.0, alt.r, alt.g, alt.b, alt.a);
            if cr.set_source(&gecis).is_ok() {
                let _ = cr.fill();
            }

            // Ortalama çizgisi (2 px)
            cr.new_path();
            for (i, n) in parca.iter().enumerate() {
                let x = x_konum(n.zaman_ms);
                let y = y_konum(n.ort);
                if i == 0 {
                    cr.move_to(x, y);
                } else {
                    cr.line_to(x, y);
                }
            }
            cr.set_source_rgba(renk.r, renk.g, renk.b, renk.a);
            cr.set_line_width(2.0);
            cr.set_line_join(LineJoin::Round);
            cr.set_line_cap(LineCap::Round);
            let _ = cr.stroke();
        }
    }

    // Seçilen an dikey çizgisi
    if let Some(secilen) = ayar.secilen_ms {
        let sx = x_konum(secilen);
        cr.set_source_rgba(
            palet.yazi_soluk.r,
            palet.yazi_soluk.g,
            palet.yazi_soluk.b,
            0.85,
        );
        cr.set_line_width(1.5);
        cr.move_to(sx, 2.0);
        cr.line_to(sx, h - 2.0);
        let _ = cr.stroke();
    }

    if let Some(ref etiket) = ayar.tavan_etiketi {
        tavan_etiketi_ciz(cr, etiket, palet);
    }

    let _ = cr.restore();
}

/// Grafiklerin altında tek ortak zaman ekseni etiketlerini çakışmadan çizer.
pub fn zaman_ekseni_ciz(
    cr: &Context,
    genislik: i32,
    yukseklik: i32,
    bas_ms: u64,
    son_ms: u64,
    etiketler: &[(u64, String)],
    palet: &RenkPaleti,
) {
    if genislik <= 4 || yukseklik <= 4 || etiketler.is_empty() || son_ms <= bas_ms {
        return;
    }
    let w = genislik as f64;
    let h = yukseklik as f64;
    let sure = (son_ms - bas_ms) as f64;

    cr.set_source_rgba(
        palet.yazi_soluk.r,
        palet.yazi_soluk.g,
        palet.yazi_soluk.b,
        palet.yazi_soluk.a,
    );
    cr.select_font_face("Sans", cairo::FontSlant::Normal, cairo::FontWeight::Normal);
    cr.set_font_size(11.0);

    let y = (h * 0.78).min(h - 2.0);
    let mut son_sag_x = -8.0_f64;

    for (i, (zaman_ms, metin)) in etiketler.iter().enumerate() {
        let oran = (zaman_ms.saturating_sub(bas_ms) as f64 / sure).clamp(0.0, 1.0);
        let merkez_x = 1.0 + oran * (w - 2.0);
        let metin_w = cr
            .text_extents(metin)
            .map(|e| e.width())
            .unwrap_or(metin.len() as f64 * 6.5);

        let x = if i == 0 {
            2.0
        } else if i + 1 == etiketler.len() {
            (w - metin_w - 2.0).max(2.0)
        } else {
            (merkez_x - metin_w / 2.0).clamp(2.0, (w - metin_w - 2.0).max(2.0))
        };

        if x >= son_sag_x + 8.0 {
            cr.move_to(x, y);
            let _ = cr.show_text(metin);
            son_sag_x = x + metin_w;
        }
    }
}

fn cerceve_ve_kirpma_hazirla(
    cr: &Context,
    w: f64,
    h: f64,
    yaricap: f64,
    palet: &RenkPaleti,
) -> bool {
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

    if cr.save().is_err() {
        return false;
    }
    yuvarlak_dikdortgen(cr, 1.0, 1.0, (w - 2.0).max(1.0), (h - 2.0).max(1.0), yaricap);
    cr.clip();
    true
}

fn yatay_izgara_ciz(cr: &Context, w: f64, ic_ust: f64, cizim_h: f64, palet: &RenkPaleti) {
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

fn tavan_etiketi_ciz(cr: &Context, etiket: &str, palet: &RenkPaleti) {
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
