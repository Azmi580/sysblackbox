//! Sayı, boyut, hız, sıcaklık ve süre biçimleme yardımcıları.
//!
//! Sayı ve yüzde biçimi seçili dile uyar (`tr`: `%21`, `6,6 GiB`; `en`: `21%`, `6.6 GiB`).
//! NaN, sonsuz ve sıfıra bölme durumlarına karşı güvenlidir.

use ortak::metin::{doldur, metin, Dil};

/// Sonlu değilse `0.0`, sonluysa `[0.0, 100.0]` aralığına sıkıştırır.
pub fn temiz_yuzde(deger: f32) -> f32 {
    if deger.is_finite() {
        deger.clamp(0.0, 100.0)
    } else {
        0.0
    }
}

/// Sonlu değilse `None` döndürür.
pub fn temiz_sonlu(deger: f32) -> Option<f32> {
    deger.is_finite().then_some(deger)
}

/// Sonlu ve negatif değilse `Some(deger)` döndürür.
pub fn temiz_negatif_olmayan(deger: f32) -> Option<f32> {
    (deger.is_finite() && deger >= 0.0).then_some(deger)
}

/// Sıfıra bölme güvenli oran (`0.0..=1.0`).
pub fn oran(pay: u64, payda: u64) -> f64 {
    if payda == 0 {
        0.0
    } else {
        (pay as f64 / payda as f64).clamp(0.0, 1.0)
    }
}

/// Ondalık sayıyı seçili dilin ayırıcısıyla biçimler (`tr`: virgül, `en`: nokta).
pub fn ondalik(deger: f64, basamak: usize, dil: Dil) -> String {
    if !deger.is_finite() {
        return "—".to_owned();
    }
    let ham = format!("{deger:.basamak$}");
    match dil {
        Dil::Tr => ham.replace('.', ","),
        Dil::En => ham,
    }
}

/// Yüzdeyi tam sayı olarak dile uygun biçimler (`tr`: `%37`, `en`: `37%`).
pub fn yuzde_tam(deger: f32, dil: Dil) -> String {
    let v = temiz_yuzde(deger).round() as u32;
    yuzde_tamsayi(v, dil)
}

/// Tamsayı yüzdeyi dile uygun biçimler (`tr`: `%37`, `en`: `37%`).
pub fn yuzde_tamsayi(deger: u32, dil: Dil) -> String {
    let v = deger.min(100);
    match dil {
        Dil::Tr => format!("%{v}"),
        Dil::En => format!("{v}%"),
    }
}

/// Ondalıklı yüzdeyi dile uygun biçimler (`tr`: `%37,4`, `en`: `37.4%`).
pub fn yuzde_ondalik(deger: f32, dil: Dil) -> String {
    let s = ondalik(temiz_yuzde(deger) as f64, 1, dil);
    match dil {
        Dil::Tr => format!("%{s}"),
        Dil::En => format!("{s}%"),
    }
}

/// Sıcaklığı biçimler (ör. `70°C`).
pub fn sicaklik(deger: f32) -> String {
    match temiz_sonlu(deger) {
        Some(v) => format!("{}°C", v.round() as i32),
        None => "—".to_owned(),
    }
}

/// Gücü watt olarak biçimler (`tr`: `42,5 W`, `en`: `42.5 W`).
pub fn watt(deger: f32, dil: Dil) -> String {
    match temiz_negatif_olmayan(deger) {
        Some(v) => format!("{} W", ondalik(v as f64, 1, dil)),
        None => "—".to_owned(),
    }
}

/// MHz cinsinden frekansı GHz olarak biçimler (`tr`: `3,65 GHz`, `en`: `3.65 GHz`).
pub fn frekans_ghz(mhz: u32, dil: Dil) -> String {
    if mhz >= 1000 {
        format!("{} GHz", ondalik(mhz as f64 / 1000.0, 2, dil))
    } else {
        format!("{mhz} MHz")
    }
}

/// Bayt boyutunu ikili (KiB/MiB/GiB/TiB) birimle biçimler.
pub fn bayt(deger: u64, dil: Dil) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = KIB * 1024.0;
    const GIB: f64 = MIB * 1024.0;
    const TIB: f64 = GIB * 1024.0;

    let d = deger as f64;
    if d >= TIB {
        format!("{} TiB", ondalik(d / TIB, 2, dil))
    } else if d >= GIB {
        format!("{} GiB", ondalik(d / GIB, 1, dil))
    } else if d >= MIB {
        format!("{} MiB", ondalik(d / MIB, 1, dil))
    } else if d >= KIB {
        format!("{} KiB", ondalik(d / KIB, 1, dil))
    } else {
        format!("{deger} B")
    }
}

/// Bayt/saniye hızı için ondalık (1000 tabanlı) bölen, birim ve ondalık basamak sayısını seçer.
pub fn hiz_birimi(bayt_sn: u64) -> (f64, &'static str, usize) {
    const KB: f64 = 1_000.0;
    const MB: f64 = 1_000_000.0;
    const GB: f64 = 1_000_000_000.0;

    let d = bayt_sn as f64;
    if d >= GB {
        (GB, "GB/s", 2)
    } else if d >= MB {
        (MB, "MB/s", 1)
    } else if d >= KB {
        (KB, "KB/s", 1)
    } else {
        (1.0, "B/s", 0)
    }
}

/// Bayt/saniye hızını ondalık (KB/s, MB/s, GB/s) birimle biçimler.
pub fn hiz(bayt_sn: u64, dil: Dil) -> String {
    let (bolen, birim, basamak) = hiz_birimi(bayt_sn);
    if bolen <= 1.0 {
        format!("{bayt_sn} {birim}")
    } else {
        format!("{} {birim}", ondalik(bayt_sn as f64 / bolen, basamak, dil))
    }
}

/// İşlemci sırası bekleme gecikmesini `ms/sn` (`en`: `ms/s`) biriminde biçimler.
pub fn bekleme_ms_sn(deger: f64, dil: Dil) -> String {
    if !deger.is_finite() || deger < 0.0 {
        return "–".to_owned();
    }
    let m = metin(dil);
    format!("{} {}", ondalik(deger, 1, dil), m.birim_ms_sn)
}

/// Açık kalma süresini seçili dile göre biçimler (`tr`: `2 gün 4 sa 15 dk`, `en`: `2d 4h 15m`).
pub fn sure(saniye: u64, dil: Dil) -> String {
    let m = metin(dil);
    let gun = saniye / 86_400;
    let saat = (saniye % 86_400) / 3_600;
    let dakika = (saniye % 3_600) / 60;
    let sn = saniye % 60;

    match dil {
        Dil::Tr => {
            if gun > 0 {
                format!("{gun} {} {saat} {} {dakika} {}", m.birim_gun, m.birim_saat, m.birim_dakika)
            } else if saat > 0 {
                format!("{saat} {} {dakika} {}", m.birim_saat, m.birim_dakika)
            } else if dakika > 0 {
                format!("{dakika} {} {sn} {}", m.birim_dakika, m.birim_saniye)
            } else {
                format!("{sn} {}", m.birim_saniye)
            }
        }
        Dil::En => {
            if gun > 0 {
                format!("{gun}{} {saat}{} {dakika}{}", m.birim_gun, m.birim_saat, m.birim_dakika)
            } else if saat > 0 {
                format!("{saat}{} {dakika}{}", m.birim_saat, m.birim_dakika)
            } else if dakika > 0 {
                format!("{dakika}{} {sn}{}", m.birim_dakika, m.birim_saniye)
            } else {
                format!("{sn}{}", m.birim_saniye)
            }
        }
    }
}

/// Grafik geçmiş penceresini kısa metin olarak biçimler (`tr`: `Son 2 dk`, `en`: `Last 2m`).
pub fn pencere_suresi(saniye: u64, dil: Dil) -> String {
    let m = metin(dil);
    if saniye >= 3600 {
        let sa = (saniye / 3600).to_string();
        let dk_sayi = (saniye % 3600) / 60;
        if dk_sayi == 0 {
            doldur(m.pencere_son_sa, &[("sa", &sa)])
        } else {
            let dk = dk_sayi.to_string();
            doldur(m.pencere_son_sa_dk, &[("sa", &sa), ("dk", &dk)])
        }
    } else if saniye >= 60 {
        let dk = (saniye / 60).to_string();
        let sn_sayi = saniye % 60;
        if sn_sayi == 0 {
            doldur(m.pencere_son_dk, &[("dk", &dk)])
        } else {
            let sn = sn_sayi.to_string();
            doldur(m.pencere_son_dk_sn, &[("dk", &dk), ("sn", &sn)])
        }
    } else {
        let sn = saniye.to_string();
        doldur(m.pencere_son_sn, &[("sn", &sn)])
    }
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn yuzde_ve_sonlu_korumasi() {
        assert_eq!(temiz_yuzde(f32::NAN), 0.0);
        assert_eq!(temiz_yuzde(f32::INFINITY), 0.0);
        assert_eq!(temiz_yuzde(-5.0), 0.0);
        assert_eq!(temiz_yuzde(140.0), 100.0);
        assert_eq!(yuzde_tam(37.6, Dil::Tr), "%38");
        assert_eq!(yuzde_tam(37.6, Dil::En), "38%");
        assert_eq!(yuzde_ondalik(37.4, Dil::Tr), "%37,4");
        assert_eq!(yuzde_ondalik(37.4, Dil::En), "37.4%");
        assert_eq!(ondalik(37.4, 1, Dil::Tr), "37,4");
        assert_eq!(ondalik(37.4, 1, Dil::En), "37.4");
    }

    #[test]
    fn bayt_bicimleme() {
        assert_eq!(bayt(0, Dil::Tr), "0 B");
        assert_eq!(bayt(512, Dil::Tr), "512 B");
        assert_eq!(bayt(1536, Dil::Tr), "1,5 KiB");
        assert_eq!(bayt(1536, Dil::En), "1.5 KiB");
        assert_eq!(bayt(1024 * 1024 * 2, Dil::Tr), "2,0 MiB");
        assert_eq!(bayt(1024 * 1024 * 1024 * 16, Dil::En), "16.0 GiB");
        assert_eq!(bayt(1024_u64.pow(4) * 2, Dil::Tr), "2,00 TiB");
    }

    #[test]
    fn hiz_bicimleme() {
        assert_eq!(hiz(0, Dil::Tr), "0 B/s");
        assert_eq!(hiz(750, Dil::Tr), "750 B/s");
        assert_eq!(hiz(2_500, Dil::Tr), "2,5 KB/s");
        assert_eq!(hiz(2_500, Dil::En), "2.5 KB/s");
        assert_eq!(hiz(45_200_000, Dil::Tr), "45,2 MB/s");
        assert_eq!(hiz(1_500_000_000, Dil::En), "1.50 GB/s");
    }

    #[test]
    fn sure_bicimleme() {
        assert_eq!(sure(45, Dil::Tr), "45 sn");
        assert_eq!(sure(45, Dil::En), "45s");
        assert_eq!(sure(125, Dil::Tr), "2 dk 5 sn");
        assert_eq!(sure(125, Dil::En), "2m 5s");
        assert_eq!(sure(3_665, Dil::Tr), "1 sa 1 dk");
        assert_eq!(sure(90_060, Dil::Tr), "1 gün 1 sa 1 dk");
        assert_eq!(sure(90_060, Dil::En), "1d 1h 1m");
    }

    #[test]
    fn oran_sifira_bolme_guvenli() {
        assert_eq!(oran(10, 0), 0.0);
        assert_eq!(oran(50, 100), 0.5);
        assert_eq!(oran(200, 100), 1.0);
    }

    #[test]
    fn pencere_suresi_bicimleme() {
        assert_eq!(pencere_suresi(45, Dil::Tr), "Son 45 sn");
        assert_eq!(pencere_suresi(45, Dil::En), "Last 45s");
        assert_eq!(pencere_suresi(120, Dil::Tr), "Son 2 dk");
        assert_eq!(pencere_suresi(120, Dil::En), "Last 2m");
        assert_eq!(pencere_suresi(90, Dil::Tr), "Son 1 dk 30 sn");
        assert_eq!(pencere_suresi(3600, Dil::Tr), "Son 1 sa");
        assert_eq!(pencere_suresi(3600, Dil::En), "Last 1h");
    }

    #[test]
    fn bekleme_ms_sn_bicimleme() {
        assert_eq!(bekleme_ms_sn(12.34, Dil::Tr), "12,3 ms/sn");
        assert_eq!(bekleme_ms_sn(12.34, Dil::En), "12.3 ms/s");
        assert_eq!(bekleme_ms_sn(0.0, Dil::Tr), "0,0 ms/sn");
        assert_eq!(bekleme_ms_sn(f64::NAN, Dil::Tr), "–");
        assert_eq!(bekleme_ms_sn(-1.0, Dil::En), "–");
    }
}
