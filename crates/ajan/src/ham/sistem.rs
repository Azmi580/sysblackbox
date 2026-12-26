//! Standart kütüphanede karşılığı olmayan Linux çağrıları.

use std::ffi::CString;
use std::fs::File;
use std::io;
use std::os::fd::{AsRawFd, RawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::atomic::{AtomicI32, Ordering};
use std::time::{Duration, Instant};

/// Kapanma isteğini ana döngüye taşıyan eventfd.
static KAPANMA: AtomicI32 = AtomicI32::new(-1);

pub fn kullanici_no() -> u32 {
    // SAFETY: geteuid parametre almaz ve başarısız olmaz.
    unsafe { libc::geteuid() }
}

pub fn sayfa_boyu() -> u64 {
    // SAFETY: sysconf yalnız sayı alır.
    u64::try_from(unsafe { libc::sysconf(libc::_SC_PAGESIZE) }).unwrap_or(4096)
}

/// /proc/PID/stat sürelerinin saniyedeki birim sayısı.
pub fn saat_tiki() -> u64 {
    // SAFETY: sysconf yalnız sayı alır.
    u64::try_from(unsafe { libc::sysconf(libc::_SC_CLK_TCK) }).unwrap_or(100)
}

/// Bağlanan sürecin kullanıcı numarası (SO_PEERCRED).
pub fn karsi_kullanici(akis: &UnixStream) -> Option<u32> {
    let mut kimlik = libc::ucred { pid: 0, uid: u32::MAX, gid: u32::MAX };
    let mut boy = size_of::<libc::ucred>() as libc::socklen_t;
    // SAFETY: gösterilen alan ucred boyutunda ve çağrı boyunca geçerli.
    let sonuc = unsafe {
        libc::getsockopt(
            akis.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&raw mut kimlik).cast(),
            &mut boy,
        )
    };
    (sonuc == 0 && boy as usize == size_of::<libc::ucred>()).then_some(kimlik.uid)
}

/// Gönderme tamponunu sabitler. Sistem varsayılanı yüzlerce MB'a ayarlanmış olabilir;
/// o durumda okumayan istemci çekirdek belleğini şişirirdi.
pub fn gonderme_tamponu(akis: &UnixStream, bayt: usize) -> io::Result<()> {
    let deger = bayt as libc::c_int;
    let boy = size_of::<libc::c_int>() as libc::socklen_t;
    // SAFETY: gösterilen alan c_int boyutunda ve çağrı boyunca geçerli.
    let sonuc = unsafe {
        libc::setsockopt(akis.as_raw_fd(), libc::SOL_SOCKET, libc::SO_SNDBUF, (&raw const deger).cast(), boy)
    };
    if sonuc == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
}

/// Beklemeden kilit almayı dener. Kilit, dosya kapanınca kendiliğinden kalkar.
pub fn kilitle(dosya: &File) -> io::Result<bool> {
    // SAFETY: tanıtıcı açık bir dosyaya ait.
    if unsafe { libc::flock(dosya.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0 {
        return Ok(true);
    }
    match io::Error::last_os_error() {
        h if h.kind() == io::ErrorKind::WouldBlock => Ok(false),
        h => Err(h),
    }
}

/// Dosya sisteminin (toplam, kullanılan) baytı.
pub fn alan(yol: &Path) -> Option<(u64, u64)> {
    let yol = CString::new(yol.as_os_str().as_bytes()).ok()?;
    // SAFETY: statvfs yalnız sayılardan oluşur, sıfırlarla başlatılabilir.
    let mut b: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: yol sıfırla biten metin, b yazılabilir ve doğru türde.
    if unsafe { libc::statvfs(yol.as_ptr(), &mut b) } != 0 {
        return None;
    }
    let dolu = b.f_blocks.saturating_sub(b.f_bfree);
    Some((b.f_blocks.saturating_mul(b.f_frsize), dolu.saturating_mul(b.f_frsize)))
}

/// SIGTERM, SIGINT ve SIGHUP gelince kapanma tanıtıcısı okunur hale gelir.
pub fn kapanmayi_kur() -> io::Result<RawFd> {
    // SAFETY: eventfd yalnız sayı alır.
    let fd = unsafe { libc::eventfd(0, libc::EFD_CLOEXEC | libc::EFD_NONBLOCK) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    KAPANMA.store(fd, Ordering::SeqCst);
    // SAFETY: sigaction sıfırlarla başlatılabilir.
    let mut eylem: libc::sigaction = unsafe { std::mem::zeroed() };
    eylem.sa_sigaction = sinyal_geldi as extern "C" fn(libc::c_int) as usize;
    eylem.sa_flags = libc::SA_RESTART;
    for sinyal in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
        // SAFETY: işleyici yalnız sinyal içinde güvenli olan write'ı çağırır.
        if unsafe { libc::sigaction(sinyal, &eylem, std::ptr::null_mut()) } != 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(fd)
}

extern "C" fn sinyal_geldi(_: libc::c_int) {
    // SAFETY: errno'nun adresi iş parçacığına özel ve her zaman geçerli.
    let errno = unsafe { libc::__errno_location() };
    // SAFETY: kesilen kodun gördüğü hata numarası değişmesin diye saklanır.
    let eski = unsafe { *errno };
    kapanma_iste();
    // SAFETY: yukarıdaki adres hâlâ geçerli.
    unsafe { *errno = eski };
}

/// Sinyal işleyicisinden ve menüden çağrılabilir.
pub fn kapanma_iste() {
    let bir = 1u64;
    // SAFETY: 8 baytlık geçerli alan yazılır; geçersiz tanıtıcıda çağrı yalnız hata döner.
    unsafe { libc::write(KAPANMA.load(Ordering::SeqCst), (&raw const bir).cast(), 8) };
}

/// Tanıtıcıları en çok `sure` kadar bekler; her biri için gelen poll olaylarını verir.
/// `(tanıtıcı, okuma beklensin mi)`: beklenmiyorsa yalnız kopma ve hata bildirilir.
pub fn bekle(tanitici: &[(RawFd, bool)], sure: Duration) -> Vec<bool> {
    let mut liste: Vec<libc::pollfd> = tanitici
        .iter()
        .map(|&(fd, oku)| libc::pollfd { fd, events: if oku { libc::POLLIN } else { 0 }, revents: 0 })
        .collect();
    let bitis = Instant::now().checked_add(sure);
    let sonuc = loop {
        let kalan = bitis.map_or(sure, |b| b.saturating_duration_since(Instant::now()));
        // Yukarı yuvarla; yoksa son milisaniyede boşa döner.
        let ms = kalan.as_micros().div_ceil(1000).min(i32::MAX as u128) as i32;
        // SAFETY: gösterge ve uzunluk aynı Vec'e ait.
        let sonuc = unsafe { libc::poll(liste.as_mut_ptr(), liste.len() as libc::nfds_t, ms) };
        // Sinyal beklemeyi keser. Kalan süreyle yinelenir; sinyal kapanma isteğiyse tanıtıcısı artık okunurdur.
        if sonuc >= 0 || io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
            break sonuc;
        }
    };
    liste.iter().map(|p| sonuc > 0 && p.revents != 0).collect()
}

#[cfg(test)]
mod testler {
    use super::*;
    use std::sync::mpsc::channel;

    extern "C" fn bos_isleyici(_: libc::c_int) {}

    /// `bekle` çağıran iş parçacığına sinyal yollar; sonucu ve bekleme süresini verir.
    fn sinyalle(fd: RawFd, sinyal: libc::c_int, sure: Duration) -> (bool, Duration) {
        let (yolla, al) = channel();
        let p = std::thread::spawn(move || {
            // SAFETY: parametresiz çağrı.
            yolla.send(unsafe { libc::pthread_self() }).unwrap();
            let once = Instant::now();
            (bekle(&[(fd, true)], sure)[0], once.elapsed())
        });
        let hedef = al.recv().unwrap();
        std::thread::sleep(Duration::from_millis(100));
        // SAFETY: iş parçacığı henüz join edilmedi, kimliği geçerli.
        assert_eq!(unsafe { libc::pthread_kill(hedef, sinyal) }, 0);
        p.join().unwrap()
    }

    #[test]
    fn sinyal_beklemeyi_erken_bitirmez_kapanma_kacmaz() {
        let fd = kapanmayi_kur().unwrap();
        // SAFETY: sigaction sıfırlarla başlatılabilir; işleyici hiçbir şey yapmaz.
        unsafe {
            let mut eylem: libc::sigaction = std::mem::zeroed();
            eylem.sa_sigaction = bos_isleyici as extern "C" fn(libc::c_int) as usize;
            assert_eq!(libc::sigaction(libc::SIGUSR1, &eylem, std::ptr::null_mut()), 0);
        }
        let (olay, gecen) = sinyalle(fd, libc::SIGUSR1, Duration::from_millis(400));
        assert!(!olay && gecen >= Duration::from_millis(400), "{gecen:?}");
        let (olay, gecen) = sinyalle(fd, libc::SIGTERM, Duration::from_secs(20));
        assert!(olay && gecen < Duration::from_secs(10), "{gecen:?}");
    }
}
