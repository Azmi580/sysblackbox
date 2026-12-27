//! Sürecin çıktısını sınırlı bellekle okuma.

use std::collections::VecDeque;
use std::io::{BufRead, ErrorKind, Read, Result};

const EN_BUYUK_GUNLUK: usize = 8 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub enum Okunan {
    Satir,
    /// Sınırı aşan satır; atıldı, biriktirilmedi.
    Uzun,
    Son,
}

/// Bir satırı `tampon`a okur. Sonu gelmeden kapanan satır yarımdır, verilmez.
pub fn satir_oku(kaynak: &mut impl BufRead, tampon: &mut Vec<u8>, sinir: usize) -> Result<Okunan> {
    tampon.clear();
    let mut uzun = false;
    loop {
        let parca = match kaynak.fill_buf() {
            Ok(p) => p,
            Err(h) if h.kind() == ErrorKind::Interrupted => continue,
            Err(h) => return Err(h),
        };
        if parca.is_empty() {
            return Ok(Okunan::Son);
        }
        let satir_sonu = parca.iter().position(|b| *b == b'\n');
        let boy = satir_sonu.map_or(parca.len(), |i| i + 1);
        uzun |= tampon.len() + boy > sinir;
        if !uzun {
            tampon.extend_from_slice(&parca[..boy]);
        }
        kaynak.consume(boy);
        if satir_sonu.is_some() {
            return Ok(if uzun { Okunan::Uzun } else { Okunan::Satir });
        }
    }
}

/// stderr'in yalnız son kısmı tutulur.
#[derive(Default)]
pub struct Gunluk(VecDeque<u8>);

impl Gunluk {
    pub fn ekle(&mut self, veri: &[u8]) {
        self.0.extend(veri);
        self.0.drain(..self.0.len().saturating_sub(EN_BUYUK_GUNLUK));
    }

    /// Satır sonu dışındaki denetim karakterleri atılır.
    pub fn metin(&self) -> String {
        let baytlar: Vec<u8> = self.0.iter().copied().collect();
        String::from_utf8_lossy(&baytlar).chars().filter(|c| *c == '\n' || !c.is_control()).collect()
    }
}

/// Kaynak kapanana kadar okur; okunmazsa dolan boru süreci durdururdu.
pub fn gunluge_oku(mut kaynak: impl Read, mut ekle: impl FnMut(&[u8])) {
    let mut t = [0; 4096];
    loop {
        match kaynak.read(&mut t) {
            Ok(0) => return,
            Ok(n) => ekle(&t[..n]),
            Err(h) if h.kind() == ErrorKind::Interrupted => {}
            Err(_) => return,
        }
    }
}

#[cfg(test)]
mod testler {
    use super::*;
    use std::io::BufReader;

    #[test]
    fn sinir_tam_yerinde() {
        let veri = b"1234\n12345\n\nab\nyarim";
        let mut o = BufReader::with_capacity(3, &veri[..]);
        let mut t = Vec::new();
        let mut oku = || (satir_oku(&mut o, &mut t, 5).unwrap(), t.clone());
        assert_eq!(oku(), (Okunan::Satir, b"1234\n".to_vec()));
        assert_eq!(oku().0, Okunan::Uzun);
        assert_eq!(oku(), (Okunan::Satir, b"\n".to_vec()));
        assert_eq!(oku(), (Okunan::Satir, b"ab\n".to_vec()));
        assert_eq!(oku().0, Okunan::Son);
    }

    #[test]
    fn uzun_satir_bellekte_birikmez() {
        let mut o = BufReader::new(std::io::repeat(b'x').take(50_000_000));
        let mut t = Vec::new();
        assert_eq!(satir_oku(&mut o, &mut t, 1000).unwrap(), Okunan::Son);
        assert!(t.capacity() < 100_000);
    }

    #[test]
    fn gunluk_sinirli() {
        let mut g = Gunluk::default();
        gunluge_oku(std::io::repeat(b'x').take(100_000), |v| g.ekle(v));
        g.ekle(b"\x1b[31mson\n");
        assert!(g.metin().ends_with("[31mson\n") && g.metin().len() <= EN_BUYUK_GUNLUK);
    }
}
