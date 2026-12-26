//! Üst bardaki renkli yonga ve ekran kartı simgeleri. Resim dosyası ya da çizim kütüphanesi gerekmez.
//!
//! Şekiller 16x16 birimlik alanda tanımlıdır; istenen boya kenar yumuşatmayla çizilir.
//! Renk sıcaklığı, içindeki dolan kısım kullanımı anlatır.

/// Doluluk bu kadar basamakla gösterilir; simge yalnız basamak değişince yeniden yollanır.
pub const BASAMAK: u8 = 8;
/// Üst bar 16 piksel ister; büyük boylar yüksek çözünürlüklü ekranlar içindir.
const BOYLAR: [i32; 3] = [16, 32, 48];
/// Piksel başına her yönde örnek sayısı.
const ORNEK: i32 = 4;
/// Boş kısmın saydamlığı: şeklin sınırı koyu üst barda belli olur.
const BOS: f32 = 0.28;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Cihaz {
    Islemci,
    EkranKarti,
}

pub fn basamak(yuzde: Option<f32>) -> u8 {
    (yuzde.unwrap_or(0.0).clamp(0.0, 100.0) * f32::from(BASAMAK) / 100.0).round() as u8
}

pub fn ciz(cihaz: Cihaz, renk: [u8; 3], doluluk: u8) -> Vec<ksni::Icon> {
    let dolu = f32::from(doluluk.min(BASAMAK)) / f32::from(BASAMAK);
    let nokta = match cihaz {
        Cihaz::Islemci => islemci,
        Cihaz::EkranKarti => ekran_karti,
    };
    BOYLAR
        .into_iter()
        .map(|boy| {
            let birim = |piksel: i32, ornek: i32| {
                (piksel as f32 + (ornek as f32 + 0.5) / ORNEK as f32) * 16.0 / boy as f32
            };
            let data = (0..boy * boy)
                .flat_map(|i| {
                    let toplam: f32 = (0..ORNEK * ORNEK)
                        .map(|o| nokta(birim(i % boy, o % ORNEK), birim(i / boy, o / ORNEK), dolu))
                        .sum();
                    let saydamlik = (toplam * 255.0 / (ORNEK * ORNEK) as f32).round() as u8;
                    [saydamlik, renk[0], renk[1], renk[2]]
                })
                .collect();
            ksni::Icon { width: boy, height: boy, data }
        })
        .collect()
}

fn icinde(d: f32, az: f32, cok: f32) -> bool {
    (az..cok).contains(&d)
}

/// Dört yanında dörder bacağı olan kare yonga.
fn islemci(x: f32, y: f32, dolu: f32) -> f32 {
    if icinde(x, 4.0, 12.0) && icinde(y, 4.0, 12.0) {
        return if y >= 12.0 - 8.0 * dolu { 1.0 } else { BOS };
    }
    if icinde(x, 3.0, 13.0) && icinde(y, 3.0, 13.0) {
        return 1.0;
    }
    let bacak = |d: f32| [4.0, 6.0, 9.0, 11.0].iter().any(|b| icinde(d, *b, b + 1.0));
    let yan = |d: f32| icinde(d, 1.0, 3.0) || icinde(d, 13.0, 15.0);
    if (bacak(x) && yan(y)) || (bacak(y) && yan(x)) {
        1.0
    } else {
        0.0
    }
}

/// Solda montaj ayağı, ortada fan, altta yuva uçları olan ekran kartı.
fn ekran_karti(x: f32, y: f32, dolu: f32) -> f32 {
    // Fanın çevresindeki boş halka, dolu gövdede de fanı belli eder.
    let uzaklik = (x - 9.0).hypot(y - 7.0);
    if icinde(uzaklik, 1.2, 2.6) {
        return 0.0;
    }
    if icinde(x, 3.0, 15.0) && icinde(y, 3.0, 11.0) {
        let cerceve = !icinde(x, 4.0, 14.0) || !icinde(y, 4.0, 10.0);
        return if cerceve || uzaklik < 1.2 || y >= 10.0 - 6.0 * dolu { 1.0 } else { BOS };
    }
    let ayak = icinde(x, 1.0, 2.0) && icinde(y, 2.0, 14.0);
    let ayak_ucu = icinde(x, 0.0, 1.0) && icinde(y, 2.0, 3.0);
    let baglanti = icinde(x, 2.0, 3.0) && icinde(y, 4.0, 10.0);
    let yuva = icinde(y, 11.0, 13.0) && (icinde(x, 5.0, 8.0) || icinde(x, 9.0, 13.0));
    if ayak || ayak_ucu || baglanti || yuva {
        1.0
    } else {
        0.0
    }
}

#[cfg(test)]
mod testler {
    use super::*;

    fn saydamlik_toplami(cihaz: Cihaz, doluluk: u8) -> u64 {
        ciz(cihaz, [1, 2, 3], doluluk)[0].data.chunks(4).map(|p| u64::from(p[0])).sum()
    }

    #[test]
    fn boy_ve_renk_sirasi() {
        for i in ciz(Cihaz::Islemci, [1, 2, 3], 0) {
            assert_eq!(i.data.len() as i32, i.width * i.height * 4);
            assert!(i.data.chunks(4).all(|p| p[1..] == [1, 2, 3]));
        }
    }

    #[test]
    fn kullanim_arttikca_dolar() {
        for c in [Cihaz::Islemci, Cihaz::EkranKarti] {
            assert!((0..BASAMAK).all(|b| saydamlik_toplami(c, b) < saydamlik_toplami(c, b + 1)));
        }
        assert_eq!((basamak(None), basamak(Some(50.0)), basamak(Some(250.0))), (0, 4, 8));
    }
}
