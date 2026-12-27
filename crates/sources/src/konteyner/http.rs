//! Docker yanıtı için en küçük HTTP/1.x okuyucu: Content-Length, chunked ve bağlantı sonuna kadar.

use std::io::{BufRead, Read};

const EN_UZUN_SATIR: usize = 8 * 1024;
const EN_COK_BASLIK: usize = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HttpHatasi {
    /// 200 dışındaki yanıt kodu.
    Durum(u16),
    CokBuyuk,
    /// HTTP'ye uymayan ya da yarıda kesilen yanıt.
    Bozuk,
    SureDoldu,
}

impl From<std::io::Error> for HttpHatasi {
    fn from(h: std::io::Error) -> Self {
        use std::io::ErrorKind::{TimedOut, WouldBlock};
        if matches!(h.kind(), TimedOut | WouldBlock) { HttpHatasi::SureDoldu } else { HttpHatasi::Bozuk }
    }
}

enum Boy {
    Belli(usize),
    Parcali,
    SonaKadar,
}

/// Yanıtın gövdesi; en çok `sinir` bayt.
pub fn govde_oku(r: &mut impl BufRead, sinir: usize) -> Result<Vec<u8>, HttpHatasi> {
    let kod = durum_kodu(&satir_oku(r)?).ok_or(HttpHatasi::Bozuk)?;
    if kod != 200 {
        return Err(HttpHatasi::Durum(kod));
    }
    let mut govde = Vec::new();
    match basliklari_oku(r)? {
        Boy::Belli(n) => ekle(r, &mut govde, n, sinir)?,
        Boy::Parcali => parcalari_oku(r, &mut govde, sinir)?,
        Boy::SonaKadar => {
            r.take(sinir as u64 + 1).read_to_end(&mut govde)?;
            if govde.len() > sinir {
                return Err(HttpHatasi::CokBuyuk);
            }
        }
    }
    Ok(govde)
}

fn durum_kodu(satir: &str) -> Option<u16> {
    let mut alanlar = satir.split(' ');
    alanlar.next().filter(|s| s.starts_with("HTTP/1."))?;
    alanlar.next().filter(|k| k.len() == 3)?.parse().ok()
}

fn basliklari_oku(r: &mut impl BufRead) -> Result<Boy, HttpHatasi> {
    let mut uzunluk = None;
    let mut parcali = false;
    for _ in 0..EN_COK_BASLIK {
        let satir = satir_oku(r)?;
        if satir.is_empty() {
            return Ok(match (parcali, uzunluk) {
                (true, _) => Boy::Parcali,
                (false, Some(n)) => Boy::Belli(n),
                (false, None) => Boy::SonaKadar,
            });
        }
        let (ad, deger) = satir.split_once(':').ok_or(HttpHatasi::Bozuk)?;
        let deger = deger.trim();
        if ad.eq_ignore_ascii_case("content-length") {
            let n = sayi_coz(deger, 10)?;
            if uzunluk.is_some_and(|eski| eski != n) {
                return Err(HttpHatasi::Bozuk);
            }
            uzunluk = Some(n);
        } else if ad.eq_ignore_ascii_case("transfer-encoding") {
            if !deger.eq_ignore_ascii_case("chunked") {
                return Err(HttpHatasi::Bozuk);
            }
            parcali = true;
        }
    }
    Err(HttpHatasi::CokBuyuk)
}

/// Son parçadan sonra gelebilen ek başlıklar okunmaz; bağlantı zaten kapatılacak.
fn parcalari_oku(r: &mut impl BufRead, govde: &mut Vec<u8>, sinir: usize) -> Result<(), HttpHatasi> {
    loop {
        let satir = satir_oku(r)?;
        let boy = sayi_coz(satir.split(';').next().unwrap_or("").trim(), 16)?;
        if boy == 0 {
            return Ok(());
        }
        ekle(r, govde, boy, sinir)?;
        if !satir_oku(r)?.is_empty() {
            return Err(HttpHatasi::Bozuk);
        }
    }
}

/// Bellek bildirilen boya göre değil, gelen veriye göre ayrılır.
fn ekle(r: &mut impl BufRead, govde: &mut Vec<u8>, boy: usize, sinir: usize) -> Result<(), HttpHatasi> {
    if boy > sinir - govde.len() {
        return Err(HttpHatasi::CokBuyuk);
    }
    let gelen = r.take(boy as u64).read_to_end(govde)?;
    if gelen == boy { Ok(()) } else { Err(HttpHatasi::Bozuk) }
}

/// Satır sonu atılmış satır.
fn satir_oku(r: &mut impl BufRead) -> Result<String, HttpHatasi> {
    let mut satir = Vec::new();
    r.take(EN_UZUN_SATIR as u64).read_until(b'\n', &mut satir)?;
    if satir.pop() != Some(b'\n') {
        return Err(if satir.len() + 1 >= EN_UZUN_SATIR { HttpHatasi::CokBuyuk } else { HttpHatasi::Bozuk });
    }
    if satir.last() == Some(&b'\r') {
        satir.pop();
    }
    String::from_utf8(satir).map_err(|_| HttpHatasi::Bozuk)
}

/// `parse` artı işaretini kabul ettiği için basamaklar ayrıca denetlenir.
fn sayi_coz(s: &str, taban: u32) -> Result<usize, HttpHatasi> {
    if s.is_empty() || !s.chars().all(|c| c.is_digit(taban)) {
        return Err(HttpHatasi::Bozuk);
    }
    usize::from_str_radix(s, taban).map_err(|_| HttpHatasi::CokBuyuk)
}

#[cfg(test)]
mod testler {
    use super::*;

    fn oku(ham: &str, sinir: usize) -> Result<String, HttpHatasi> {
        govde_oku(&mut ham.as_bytes(), sinir).map(|g| String::from_utf8(g).unwrap())
    }

    fn yanit(govde: &str) -> String {
        format!("HTTP/1.1 200 OK\r\n{govde}")
    }

    #[test]
    fn uc_govde_bicimi() {
        assert_eq!(oku(&yanit("content-length: 5\r\n\r\nabcdeFAZLA"), 10).unwrap(), "abcde");
        let parcali = yanit("Transfer-Encoding: Chunked\r\n\r\n3\r\nabc\r\n0A;ek=1\r\n0123456789\r\n0\r\n\r\n");
        assert_eq!(oku(&parcali, 13).unwrap(), "abc0123456789");
        assert_eq!(oku("HTTP/1.0 200 OK\n\nabc", 3).unwrap(), "abc");
    }

    #[test]
    fn sinir_asilinca_durur() {
        use HttpHatasi::CokBuyuk;
        assert_eq!(oku(&yanit("Content-Length: 11\r\n\r\n"), 10), Err(CokBuyuk));
        assert_eq!(oku(&yanit("Transfer-Encoding: chunked\r\n\r\n6\r\nabcdef\r\n6\r\nabcdef\r\n"), 10), Err(CokBuyuk));
        assert_eq!(oku(&yanit("Transfer-Encoding: chunked\r\n\r\nffffffffffffffffff\r\n"), 10), Err(CokBuyuk));
        assert_eq!(oku(&yanit("\r\n12345678901"), 10), Err(CokBuyuk));
        assert_eq!(oku(&yanit(&"A: b\r\n".repeat(EN_COK_BASLIK + 1)), 10), Err(CokBuyuk));
        assert_eq!(oku(&"x".repeat(EN_UZUN_SATIR * 2), 10), Err(CokBuyuk));
    }

    #[test]
    fn bozuk_yanitlar() {
        for ham in [
            "",
            "\r\n",
            "SSH-2.0\r\n\r\n",
            "HTTP/1.1 2000 OK\r\n\r\n",
            "HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nabc",
            "HTTP/1.1 200 OK\r\nContent-Length: +5\r\n\r\nabcde",
            "HTTP/1.1 200 OK\r\nContent-Length: 5\r\nContent-Length: 4\r\n\r\nabcde",
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: gzip\r\n\r\nabcde",
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nzz\r\nabc\r\n",
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabcd\r\n0\r\n\r\n",
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n",
            "HTTP/1.1 200 OK\r\nbaşlıksız\r\n\r\n",
        ] {
            assert_eq!(oku(ham, 100), Err(HttpHatasi::Bozuk), "{ham:?}");
        }
        assert_eq!(oku("HTTP/1.1 403 Forbidden\r\n\r\n", 10), Err(HttpHatasi::Durum(403)));
    }
}
