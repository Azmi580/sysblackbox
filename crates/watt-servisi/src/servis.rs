//! Bağlanan istemcilere saniyede bir aynı watt değerini yollar.

use crate::sayac::{An, Okuma, Sayac, EN_KISA_ARALIK};
use rustix::event::{poll, PollFd, PollFlags, Timespec};
use rustix::io::Errno;
use rustix::net::sockopt::socket_peercred;
use std::io::{self, ErrorKind, Write};
use std::net::Shutdown;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::time::{Duration, Instant};

/// Bu süre istemcisiz kalan servis kapanır; yeni bağlantıda systemd yeniden başlatır.
pub const BOSTA_KAPANMA: Duration = Duration::from_secs(10);

const EN_COK_ISTEMCI: usize = 64;
/// Bir kullanıcı bütün yerleri doldurup diğerlerini dışarıda bırakamasın.
const KULLANICI_BASINA: usize = 4;

struct Bagli {
    akis: UnixStream,
    kullanici: u32,
}

/// İstemci `bosta` süresince yoksa döner. `kok` yalnız testlerde değişir.
pub fn calis(dinleyici: &UnixListener, kok: &Path, bosta: Duration) -> io::Result<()> {
    dinleyici.set_nonblocking(true)?;
    let mut sayac = Sayac::default();
    let mut istemciler: Vec<Bagli> = Vec::new();
    let mut son_istemci = Instant::now();
    let mut sonraki = Instant::now();
    loop {
        let bitis = if istemciler.is_empty() { son_istemci + bosta } else { sonraki };
        let gelen = bekle(dinleyici, bitis.saturating_duration_since(Instant::now()))?;
        if gelen {
            kabul_et(dinleyici, &mut istemciler)?;
        }
        if istemciler.is_empty() {
            // Bağlantı varken kapanılmaz; yoksa aynı istek servisi yeniden başlatır.
            if !gelen && son_istemci.elapsed() >= bosta {
                return Ok(());
            }
            continue;
        }
        son_istemci = Instant::now();
        if son_istemci < sonraki {
            continue;
        }
        match sayac.oku(kok, An::simdi()) {
            Okuma::Watt(w) => {
                let satir = format!("{w}\n");
                istemciler.retain_mut(|i| yolla(&mut i.akis, satir.as_bytes()));
            }
            Okuma::Bekle => {}
            Okuma::KaynakYok => istemciler.clear(),
        }
        if istemciler.is_empty() {
            sayac.sifirla();
        }
        // Son istemci gitmiş olsa da süre işler: bağlanıp kopmak okumayı sıklaştırmaz.
        sonraki = Instant::now() + EN_KISA_ARALIK;
    }
}

/// Bağlantı geldiyse `true`; süre dolunca `false`.
fn bekle(dinleyici: &UnixListener, sure: Duration) -> io::Result<bool> {
    let sure = Timespec::try_from(sure).map_err(io::Error::other)?;
    match poll(&mut [PollFd::new(dinleyici, PollFlags::IN)], Some(&sure)) {
        Ok(n) => Ok(n > 0),
        Err(Errno::INTR) => Ok(false),
        Err(h) => Err(h.into()),
    }
}

fn kabul_et(dinleyici: &UnixListener, istemciler: &mut Vec<Bagli>) -> io::Result<()> {
    // Sınırlı tur: bağlantı yağmuru ölçümü durdurmasın.
    for _ in 0..EN_COK_ISTEMCI {
        let akis = match dinleyici.accept() {
            Ok((akis, _)) => akis,
            Err(h) if h.kind() == ErrorKind::WouldBlock => break,
            Err(h) if matches!(h.kind(), ErrorKind::Interrupted | ErrorKind::ConnectionAborted) => continue,
            Err(h) => return Err(h),
        };
        let Ok(kimlik) = socket_peercred(&akis) else { continue };
        let kullanici = kimlik.uid.as_raw();
        let ayni = istemciler.iter().filter(|i| i.kullanici == kullanici).count();
        // Okuma yönü kapatılır: istemcinin yazdığı hiçbir şey alınmaz.
        if istemciler.len() < EN_COK_ISTEMCI
            && ayni < KULLANICI_BASINA
            && akis.set_nonblocking(true).is_ok()
            && akis.shutdown(Shutdown::Read).is_ok()
        {
            istemciler.push(Bagli { akis, kullanici });
        }
    }
    Ok(())
}

/// Kopan ya da okumayıp tamponu dolduran istemci bırakılır.
fn yolla(akis: &mut UnixStream, satir: &[u8]) -> bool {
    akis.write(satir).is_ok_and(|n| n == satir.len())
}
