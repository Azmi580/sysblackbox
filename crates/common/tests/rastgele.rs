//! Bozuk girdi denemelerinin ortak parçası: sabit tohumlu üreteç ve örnek bozucu.
#![allow(dead_code)]

/// Tur sayısı süreye bağlı değildir: aynı kod her makinede aynı girdileri görür.
/// Uzun deneme için `BOZUK_GIRDI_TUR=200000 cargo test bozuk`.
fn tur_sayisi() -> u64 {
    std::env::var("BOZUK_GIRDI_TUR").ok().and_then(|s| s.parse().ok()).unwrap_or(1500)
}

/// xorshift64*: dış bağımlılık yok, her çalışmada aynı girdi sırası.
pub struct Rastgele(u64);

impl Rastgele {
    pub fn yeni(tohum: u64) -> Self {
        Rastgele(tohum.max(1))
    }

    pub fn sayi(&mut self, sinir: usize) -> usize {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % sinir.max(1)
    }

    /// Örneklerden birini alıp birkaç yerinden bozar.
    pub fn boz(&mut self, ornekler: &[&str]) -> Vec<u8> {
        const PARCALAR: [&str; 28] = [
            "18446744073709551615", "-9223372036854775808", "1e308", "-1e308", "1e999", "NaN", "inf", "0", "-1", "null",
            "\n", "\r\n", "\0", ",", ":", "\"", "\\", "[", "]", "{", "}", "=", "ş", "\u{202e}", "%", "(", ")", " ",
        ];
        let mut v = ornekler[self.sayi(ornekler.len())].as_bytes().to_vec();
        for _ in 0..=self.sayi(6) {
            let i = self.sayi(v.len() + 1);
            let son = (i + self.sayi(12)).min(v.len());
            match self.sayi(6) {
                0 => drop(v.drain(i..son)),
                1 => {
                    let kopya = v[i..son].to_vec();
                    v.splice(i..i, kopya);
                }
                2 if self.sayi(4) == 0 => v.truncate(i),
                3 if i < v.len() => v[i] = self.sayi(256) as u8,
                4 if v.iter().any(u8::is_ascii_digit) => {
                    let yer: Vec<usize> = (0..v.len()).filter(|i| v[*i].is_ascii_digit()).collect();
                    let bas = yer[self.sayi(yer.len())];
                    let uzunluk = v[bas..].iter().take_while(|b| b.is_ascii_digit()).count();
                    v.splice(bas..bas + uzunluk, PARCALAR[self.sayi(10)].bytes());
                }
                _ => {
                    let p = PARCALAR[self.sayi(PARCALAR.len())];
                    v.splice(i..i, p.bytes());
                }
            }
        }
        v
    }

    pub fn boz_metin(&mut self, ornekler: &[&str]) -> String {
        String::from_utf8_lossy(&self.boz(ornekler)).into_owned()
    }
}

/// Örneği bozup dener. Panik olursa yazılan tur numarası ve sabit tohum hatayı yineletir.
pub fn dene(ad: &str, tohum: u64, f: impl FnMut(&mut Rastgele)) {
    turla(ad, tohum, tur_sayisi(), f);
}

/// Bir turu birkaç milisaniye süren denemeler için onda bir tur.
pub fn dene_agir(ad: &str, tohum: u64, f: impl FnMut(&mut Rastgele)) {
    turla(ad, tohum, tur_sayisi().div_ceil(10), f);
}

fn turla(ad: &str, tohum: u64, sayi: u64, mut f: impl FnMut(&mut Rastgele)) {
    struct Tur<'a>(&'a str, u64);
    impl Drop for Tur<'_> {
        fn drop(&mut self) {
            if std::thread::panicking() {
                eprintln!("{}: {}. turda", self.0, self.1);
            }
        }
    }
    let (mut r, mut tur) = (Rastgele::yeni(tohum), Tur(ad, 0));
    for _ in 0..sayi {
        tur.1 += 1;
        f(&mut r);
    }
}
