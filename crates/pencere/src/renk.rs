//! Uygulamanın tüm renk tanımları, paletleri ve durum renkleri.
//!
//! Renkler tek yerden yönetilir: Cairo çizimleri bu modüldeki `RenkPaleti` değerlerini,
//! GTK widget'ları ise `stil.css` içindeki `@define-color` karşılıklarını kullanır.
//! Uyarı ve kritik renkleri seçilen grafik paletinden bağımsızdır.

use ortak::gorunum::Palet;
use ortak::metin::Metin;

/// Ayar dosyasında tanımlı olmayan bileşenler için varsayılan uyarı/kritik eşikleri.
pub const RAM_UYARI_YUZDE: f64 = 80.0;
pub const RAM_KRITIK_YUZDE: f64 = 92.0;
pub const DISK_SICAKLIK_UYARI_C: f64 = 55.0;
pub const DISK_SICAKLIK_KRITIK_C: f64 = 70.0;
pub const DISK_MESGUL_UYARI_YUZDE: f64 = 85.0;
pub const DISK_MESGUL_KRITIK_YUZDE: f64 = 95.0;
pub const BOLUM_DOLULUK_UYARI_YUZDE: f64 = 85.0;
pub const BOLUM_DOLULUK_KRITIK_YUZDE: f64 = 95.0;

/// Cairo çizimleri için 0.0..=1.0 aralığında RGBA renk.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Renk {
    pub r: f64,
    pub g: f64,
    pub b: f64,
    pub a: f64,
}

impl Renk {
    pub const fn rgba(r: f64, g: f64, b: f64, a: f64) -> Self {
        Self { r, g, b, a }
    }

    pub const fn alfa(self, a: f64) -> Self {
        Self { a, ..self }
    }
}

/// Eşik bazlı durum düzeyi. Yalnız renkle değil yazıyla da gösterilir.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Durum {
    Normal,
    Uyari,
    Kritik,
}

impl Durum {
    /// Durumun seçili dildeki etiketi.
    pub fn yazi(self, m: &'static Metin) -> &'static str {
        match self {
            Durum::Normal => m.durum_normal,
            Durum::Uyari => m.durum_uyari,
            Durum::Kritik => m.durum_kritik,
        }
    }

    /// `stil.css` içindeki metin/rozet CSS sınıfı.
    pub fn css_sinifi(self) -> &'static str {
        match self {
            Durum::Normal => "durum-normal",
            Durum::Uyari => "durum-uyari",
            Durum::Kritik => "durum-kritik",
        }
    }

    /// Verilen değerin uyarı/kritik eşiklerine göre durumunu hesaplar.
    pub fn esikten(deger: f64, uyari: f64, kritik: f64) -> Self {
        if !deger.is_finite() {
            return Durum::Normal;
        }
        let kritik_esik = kritik.max(uyari);
        if deger >= kritik_esik {
            Durum::Kritik
        } else if deger >= uyari {
            Durum::Uyari
        } else {
            Durum::Normal
        }
    }
}

/// Açık ve koyu temaya uyarlanmış grafik ve yüzey renk paleti.
#[derive(Debug, Clone, Copy)]
pub struct RenkPaleti {
    pub cpu: Renk,
    pub gpu: Renk,
    pub bellek: Renk,
    pub onbellek: Renk,
    pub takas: Renk,
    pub disk_okuma: Renk,
    pub disk_yazma: Renk,
    pub sicaklik: Renk,
    pub guc: Renk,
    pub uyari: Renk,
    pub kritik: Renk,
    pub izgara: Renk,
    pub yazi_soluk: Renk,
    pub cubuk_arka: Renk,
    pub grafik_arka: Renk,
}

impl RenkPaleti {
    /// Seçili palet ve tema moduna (açık / koyu) göre yüksek kontrastlı renkleri döndürür.
    pub const fn al(palet: Palet, koyu: bool) -> Self {
        // Uyarı/kritik ve nötr yüzey renkleri paletten bağımsızdır.
        let (uyari, kritik, izgara, yazi_soluk, cubuk_arka, grafik_arka) = if koyu {
            (
                Renk::rgba(0.97, 0.74, 0.25, 1.0),
                Renk::rgba(0.97, 0.42, 0.42, 1.0),
                Renk::rgba(1.0, 1.0, 1.0, 0.11),
                Renk::rgba(1.0, 1.0, 1.0, 0.62),
                Renk::rgba(1.0, 1.0, 1.0, 0.12),
                Renk::rgba(1.0, 1.0, 1.0, 0.04),
            )
        } else {
            (
                Renk::rgba(0.68, 0.41, 0.0, 1.0),
                Renk::rgba(0.76, 0.14, 0.16, 1.0),
                Renk::rgba(0.0, 0.0, 0.0, 0.10),
                Renk::rgba(0.0, 0.0, 0.0, 0.58),
                Renk::rgba(0.0, 0.0, 0.0, 0.10),
                Renk::rgba(0.0, 0.0, 0.0, 0.03),
            )
        };

        let (cpu, gpu, bellek, onbellek, takas, disk_okuma, disk_yazma, sicaklik, guc) =
            match (palet, koyu) {
                // Ubuntu: turuncu, patlıcan moru, sıcak mavi ve camgöbeği
                (Palet::Ubuntu, false) => (
                    Renk::rgba(0.76, 0.27, 0.08, 1.0), // Ubuntu turuncusu (koyu)
                    Renk::rgba(0.11, 0.50, 0.30, 1.0), // Yeşil
                    Renk::rgba(0.47, 0.16, 0.44, 1.0), // Patlıcan moru
                    Renk::rgba(0.08, 0.47, 0.62, 1.0), // Camgöbeği
                    Renk::rgba(0.64, 0.38, 0.04, 1.0), // Amber
                    Renk::rgba(0.09, 0.48, 0.50, 1.0), // Deniz yeşili
                    Renk::rgba(0.76, 0.29, 0.10, 1.0), // Yanık turuncu
                    Renk::rgba(0.74, 0.24, 0.12, 1.0), // Kiremit
                    Renk::rgba(0.60, 0.41, 0.02, 1.0), // Koyu altın
                ),
                (Palet::Ubuntu, true) => (
                    Renk::rgba(0.95, 0.50, 0.28, 1.0),
                    Renk::rgba(0.36, 0.84, 0.55, 1.0),
                    Renk::rgba(0.84, 0.52, 0.82, 1.0),
                    Renk::rgba(0.38, 0.80, 0.92, 1.0),
                    Renk::rgba(0.95, 0.72, 0.30, 1.0),
                    Renk::rgba(0.34, 0.82, 0.78, 1.0),
                    Renk::rgba(0.96, 0.52, 0.32, 1.0),
                    Renk::rgba(0.96, 0.48, 0.34, 1.0),
                    Renk::rgba(0.94, 0.78, 0.30, 1.0),
                ),

                // Okyanus: derin mavi, turkuaz, mercan
                (Palet::Okyanus, false) => (
                    Renk::rgba(0.08, 0.39, 0.75, 1.0),
                    Renk::rgba(0.05, 0.50, 0.48, 1.0),
                    Renk::rgba(0.28, 0.29, 0.74, 1.0),
                    Renk::rgba(0.06, 0.50, 0.68, 1.0),
                    Renk::rgba(0.72, 0.34, 0.14, 1.0),
                    Renk::rgba(0.06, 0.48, 0.64, 1.0),
                    Renk::rgba(0.74, 0.28, 0.24, 1.0),
                    Renk::rgba(0.76, 0.31, 0.16, 1.0),
                    Renk::rgba(0.58, 0.43, 0.02, 1.0),
                ),
                (Palet::Okyanus, true) => (
                    Renk::rgba(0.38, 0.72, 0.98, 1.0),
                    Renk::rgba(0.30, 0.85, 0.78, 1.0),
                    Renk::rgba(0.58, 0.62, 0.98, 1.0),
                    Renk::rgba(0.36, 0.84, 0.96, 1.0),
                    Renk::rgba(0.96, 0.62, 0.40, 1.0),
                    Renk::rgba(0.34, 0.82, 0.94, 1.0),
                    Renk::rgba(0.96, 0.54, 0.48, 1.0),
                    Renk::rgba(0.97, 0.58, 0.38, 1.0),
                    Renk::rgba(0.94, 0.80, 0.34, 1.0),
                ),

                // Orman: çam yeşili, yosun, toprak ve kehribar
                (Palet::Orman, false) => (
                    Renk::rgba(0.12, 0.48, 0.24, 1.0),
                    Renk::rgba(0.08, 0.48, 0.46, 1.0),
                    Renk::rgba(0.36, 0.44, 0.12, 1.0),
                    Renk::rgba(0.12, 0.45, 0.62, 1.0),
                    Renk::rgba(0.66, 0.36, 0.08, 1.0),
                    Renk::rgba(0.13, 0.50, 0.28, 1.0),
                    Renk::rgba(0.68, 0.34, 0.10, 1.0),
                    Renk::rgba(0.72, 0.30, 0.12, 1.0),
                    Renk::rgba(0.58, 0.42, 0.04, 1.0),
                ),
                (Palet::Orman, true) => (
                    Renk::rgba(0.42, 0.86, 0.52, 1.0),
                    Renk::rgba(0.34, 0.84, 0.76, 1.0),
                    Renk::rgba(0.74, 0.86, 0.40, 1.0),
                    Renk::rgba(0.42, 0.78, 0.94, 1.0),
                    Renk::rgba(0.95, 0.66, 0.34, 1.0),
                    Renk::rgba(0.40, 0.86, 0.56, 1.0),
                    Renk::rgba(0.95, 0.60, 0.34, 1.0),
                    Renk::rgba(0.96, 0.55, 0.36, 1.0),
                    Renk::rgba(0.94, 0.80, 0.36, 1.0),
                ),

                // Neon: yüksek enerjili camgöbeği, macenta, elektrik moru
                (Palet::Neon, false) => (
                    Renk::rgba(0.04, 0.46, 0.66, 1.0),
                    Renk::rgba(0.68, 0.10, 0.52, 1.0),
                    Renk::rgba(0.44, 0.18, 0.80, 1.0),
                    Renk::rgba(0.05, 0.50, 0.46, 1.0),
                    Renk::rgba(0.72, 0.32, 0.04, 1.0),
                    Renk::rgba(0.04, 0.48, 0.62, 1.0),
                    Renk::rgba(0.72, 0.12, 0.48, 1.0),
                    Renk::rgba(0.78, 0.24, 0.14, 1.0),
                    Renk::rgba(0.58, 0.42, 0.02, 1.0),
                ),
                (Palet::Neon, true) => (
                    Renk::rgba(0.26, 0.88, 0.96, 1.0),
                    Renk::rgba(0.98, 0.42, 0.78, 1.0),
                    Renk::rgba(0.72, 0.52, 0.99, 1.0),
                    Renk::rgba(0.30, 0.90, 0.74, 1.0),
                    Renk::rgba(0.99, 0.68, 0.28, 1.0),
                    Renk::rgba(0.28, 0.88, 0.94, 1.0),
                    Renk::rgba(0.98, 0.44, 0.74, 1.0),
                    Renk::rgba(0.99, 0.50, 0.38, 1.0),
                    Renk::rgba(0.96, 0.86, 0.30, 1.0),
                ),

                // Renk körü dostu (Okabe-Ito uyarlaması: mavi, turuncu, gök mavisi, eflatun, deniz yeşili)
                (Palet::RenkKoru, false) => (
                    Renk::rgba(0.0, 0.40, 0.68, 1.0),  // Mavi
                    Renk::rgba(0.0, 0.49, 0.39, 1.0),  // Mavimsi yeşil
                    Renk::rgba(0.64, 0.24, 0.48, 1.0), // Kırmızımsı mor
                    Renk::rgba(0.10, 0.47, 0.72, 1.0), // Gök mavisi (koyu)
                    Renk::rgba(0.68, 0.39, 0.0, 1.0),  // Turuncu (koyu)
                    Renk::rgba(0.0, 0.40, 0.68, 1.0),  // Mavi
                    Renk::rgba(0.76, 0.33, 0.0, 1.0),  // Vermilyon
                    Renk::rgba(0.74, 0.30, 0.02, 1.0), // Koyu vermilyon
                    Renk::rgba(0.56, 0.44, 0.02, 1.0), // Koyu hardal
                ),
                (Palet::RenkKoru, true) => (
                    Renk::rgba(0.35, 0.71, 0.92, 1.0), // Gök mavisi
                    Renk::rgba(0.28, 0.84, 0.68, 1.0), // Mavimsi yeşil
                    Renk::rgba(0.88, 0.56, 0.74, 1.0), // Kırmızımsı mor
                    Renk::rgba(0.34, 0.76, 0.96, 1.0), // Açık mavi
                    Renk::rgba(0.95, 0.66, 0.20, 1.0), // Turuncu
                    Renk::rgba(0.35, 0.71, 0.92, 1.0), // Gök mavisi
                    Renk::rgba(0.95, 0.52, 0.24, 1.0), // Vermilyon
                    Renk::rgba(0.95, 0.55, 0.26, 1.0), // Vermilyon
                    Renk::rgba(0.94, 0.86, 0.34, 1.0), // Sarı
                ),
            };

        Self {
            cpu,
            gpu,
            bellek,
            onbellek,
            takas,
            disk_okuma,
            disk_yazma,
            sicaklik,
            guc,
            uyari,
            kritik,
            izgara,
            yazi_soluk,
            cubuk_arka,
            grafik_arka,
        }
    }

    /// Menüdeki küçük renk örnekleri için 3 temsili renk döndürür (CPU, GPU, Bellek).
    pub const fn ornek_renkler(palet: Palet, koyu: bool) -> [Renk; 3] {
        let p = Self::al(palet, koyu);
        [p.cpu, p.gpu, p.bellek]
    }
}

/// Bir widget'a durum CSS sınıfını uygular ve önceki durum sınıflarını temizler.
pub fn durum_sinifi_uygula(widget: &impl gtk::prelude::WidgetExt, durum: Durum) {
    for sinif in ["durum-normal", "durum-uyari", "durum-kritik"] {
        widget.remove_css_class(sinif);
    }
    widget.add_css_class(durum.css_sinifi());
}

#[cfg(test)]
mod testler {
    use super::*;

    const TUM_PALETLER: [Palet; 5] = [
        Palet::Ubuntu,
        Palet::Okyanus,
        Palet::Orman,
        Palet::Neon,
        Palet::RenkKoru,
    ];

    fn dogrusal_kanal(c: f64) -> f64 {
        if c <= 0.03928 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }

    fn bagil_parlaklik(r: Renk) -> f64 {
        0.2126 * dogrusal_kanal(r.r)
            + 0.7152 * dogrusal_kanal(r.g)
            + 0.0722 * dogrusal_kanal(r.b)
    }

    fn kontrast_orani(a: Renk, b: Renk) -> f64 {
        let la = bagil_parlaklik(a);
        let lb = bagil_parlaklik(b);
        let (acik, koyu) = if la >= lb { (la, lb) } else { (lb, la) };
        (acik + 0.05) / (koyu + 0.05)
    }

    fn renk_mesafesi(a: Renk, b: Renk) -> f64 {
        let dr = a.r - b.r;
        let dg = a.g - b.g;
        let db = a.b - b.b;
        (dr * dr + dg * dg + db * db).sqrt()
    }

    #[test]
    fn durum_esik_hesabi() {
        assert_eq!(Durum::esikten(60.0, 80.0, 95.0), Durum::Normal);
        assert_eq!(Durum::esikten(80.0, 80.0, 95.0), Durum::Uyari);
        assert_eq!(Durum::esikten(95.0, 80.0, 95.0), Durum::Kritik);
        assert_eq!(Durum::esikten(f64::NAN, 80.0, 95.0), Durum::Normal);
        assert_eq!(Durum::esikten(f64::INFINITY, 80.0, 95.0), Durum::Normal);
    }

    #[test]
    fn tum_paletler_en_az_3_kontrast_saglar() {
        // Adwaita açık kart zemini (#ffffff) ve koyu kart zemini (#303030)
        let acik_zemin = Renk::rgba(0.98, 0.98, 0.98, 1.0);
        let koyu_zemin = Renk::rgba(0.19, 0.19, 0.19, 1.0);

        for palet in TUM_PALETLER {
            for koyu in [false, true] {
                let zemin = if koyu { koyu_zemin } else { acik_zemin };
                let p = RenkPaleti::al(palet, koyu);
                let renkler = [
                    ("cpu", p.cpu),
                    ("gpu", p.gpu),
                    ("bellek", p.bellek),
                    ("onbellek", p.onbellek),
                    ("takas", p.takas),
                    ("disk_okuma", p.disk_okuma),
                    ("disk_yazma", p.disk_yazma),
                    ("sicaklik", p.sicaklik),
                    ("guc", p.guc),
                    ("uyari", p.uyari),
                    ("kritik", p.kritik),
                ];
                for (ad, renk) in renkler {
                    let k = kontrast_orani(renk, zemin);
                    assert!(
                        k >= 3.0,
                        "{palet:?} (koyu={koyu}) -> {ad} kontrastı yetersiz: {k:.2}"
                    );
                }
            }
        }
    }

    #[test]
    fn ayni_grafikteki_ciftler_ayrik_ve_uyari_paletten_bagimsiz() {
        let ubuntu_acik = RenkPaleti::al(Palet::Ubuntu, false);
        let ubuntu_koyu = RenkPaleti::al(Palet::Ubuntu, true);

        for palet in TUM_PALETLER {
            for koyu in [false, true] {
                let p = RenkPaleti::al(palet, koyu);
                let disk_fark = renk_mesafesi(p.disk_okuma, p.disk_yazma);
                assert!(
                    disk_fark >= 0.45,
                    "{palet:?} (koyu={koyu}) disk okuma/yazma çok yakın: {disk_fark:.2}"
                );
                let bellek_fark = renk_mesafesi(p.bellek, p.onbellek);
                assert!(
                    bellek_fark >= 0.30,
                    "{palet:?} (koyu={koyu}) bellek/önbellek çok yakın: {bellek_fark:.2}"
                );
                let referans = if koyu { ubuntu_koyu } else { ubuntu_acik };
                assert_eq!(p.uyari, referans.uyari);
                assert_eq!(p.kritik, referans.kritik);
            }
        }
    }
}
