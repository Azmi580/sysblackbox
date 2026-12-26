//! Servisten son watt değerini bekletmeden alır.

use rustix::io::Errno;
use rustix::net::{connect, socket_with, AddressFamily, SocketAddrUnix, SocketFlags, SocketType};
use std::io::{ErrorKind, Read};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Servis yoksa ya da değer vermeden kapattıysa yeniden denemeden önce beklenen süre.
const DENEME_ARASI: Duration = Duration::from_secs(60);
/// Servis susarsa eski değer bundan uzun gösterilmez.
const TAZELIK: Duration = Duration::from_secs(5);
/// "65535\n"
const EN_UZUN_SATIR: usize = 6;

pub struct Istemci {
    yol: PathBuf,
    akis: Option<UnixStream>,
    /// Henüz satır sonu gelmemiş parça.
    yarim: Vec<u8>,
    son: Option<(Instant, u16)>,
    sonraki_deneme: Instant,
}

impl Default for Istemci {
    fn default() -> Self {
        Self::yeni()
    }
}

impl Istemci {
    /// Bağlantı ilk `oku` çağrısında kurulur.
    pub fn yeni() -> Self {
        Self::adresle(Path::new(crate::SOKET_YOLU))
    }

    pub fn adresle(yol: &Path) -> Self {
        Istemci { yol: yol.to_owned(), akis: None, yarim: Vec::new(), son: None, sonraki_deneme: Instant::now() }
    }

    /// İşlemcinin tam watt değeri. Servis kurulu değilse, susmuşsa ya da ilk ortalama hazır değilse `None`.
    pub fn oku(&mut self) -> Option<u16> {
        let simdi = Instant::now();
        if self.akis.is_none() && simdi >= self.sonraki_deneme {
            self.sonraki_deneme = simdi + DENEME_ARASI;
            self.akis = baglan(&self.yol);
        }
        if !self.gelenleri_al(simdi) {
            self.akis = None;
            self.yarim.clear();
        }
        self.son.filter(|(an, _)| simdi.duration_since(*an) < TAZELIK).map(|(_, w)| w)
    }

    /// Bağlantı koptuysa ya da beklenmeyen veri geldiyse `false`.
    fn gelenleri_al(&mut self, simdi: Instant) -> bool {
        let Some(akis) = &mut self.akis else { return true };
        let mut tampon = [0; 512];
        // Sınırlı tur: durmadan yazan karşı taraf çağıranı oyalayamaz.
        for _ in 0..8 {
            let n = match akis.read(&mut tampon) {
                Ok(0) => return false,
                Ok(n) => n,
                Err(h) if h.kind() == ErrorKind::WouldBlock => return true,
                Err(h) if h.kind() == ErrorKind::Interrupted => continue,
                Err(_) => return false,
            };
            for &b in &tampon[..n] {
                self.yarim.push(b);
                if b == b'\n' {
                    let Some(w) = satir_coz(&self.yarim) else { return false };
                    self.son = Some((simdi, w));
                    self.yarim.clear();
                } else if self.yarim.len() >= EN_UZUN_SATIR {
                    return false;
                }
            }
        }
        true
    }
}

/// Standart `connect` servisin kuyruğu doluyken bekler; bu beklemez, dolu kuyruğu (EAGAIN) servis yok sayar.
fn baglan(yol: &Path) -> Option<UnixStream> {
    let bayrak = SocketFlags::NONBLOCK | SocketFlags::CLOEXEC;
    let soket = socket_with(AddressFamily::UNIX, SocketType::STREAM, bayrak, None).ok()?;
    match connect(&soket, &SocketAddrUnix::new(yol).ok()?) {
        // INPROGRESS: bağlantı sürüyor. Tamamlanmazsa ilk okuma hata verir ve soket bırakılır.
        Ok(()) | Err(Errno::INPROGRESS) => Some(soket.into()),
        Err(_) => None,
    }
}

fn satir_coz(satir: &[u8]) -> Option<u16> {
    let sayi = satir.strip_suffix(b"\n")?;
    // `parse` baştaki artıyı da kabul eder; sözleşmede yalnız rakam var.
    if !sayi.iter().all(u8::is_ascii_digit) {
        return None;
    }
    std::str::from_utf8(sayi).ok()?.parse().ok()
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn yalniz_tam_sayi_satiri_kabul_edilir() {
        let coz = |m: &str| satir_coz(m.as_bytes());
        assert_eq!([coz("0\n"), coz("42\n"), coz("65535\n")], [Some(0), Some(42), Some(65535)]);
        for bozuk in ["", "\n", "42", "+4\n", "-1\n", "4.2\n", "65536\n", "a\n"] {
            assert_eq!(coz(bozuk), None, "{bozuk:?}");
        }
    }
}
