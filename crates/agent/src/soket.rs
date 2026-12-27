//! Ölçümleri pencereye taşıyan tek yönlü Unix soketi ve tek ajan kilidi.
//!
//! Bütün yazmalar beklemesizdir. Okumayan istemcinin artığı kendi tamponunda durur,
//! süre dolunca istemci atılır; ana döngü hiçbir zaman istemciyi beklemez.

use crate::ham::sistem;
use std::fs::{DirBuilder, File, OpenOptions, Permissions};
use std::io::{self, ErrorKind, Write};
use std::net::Shutdown;
use std::os::fd::{AsRawFd, RawFd};
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const EN_COK_ISTEMCI: usize = 8;
/// Bekleyen verisini bu sürede okumayan istemci atılır.
const YAZMA_SINIRI: Duration = Duration::from_secs(5);

/// Çalışma klasörünü 0700 olarak hazırlar.
pub fn klasor_hazirla(klasor: &Path) -> io::Result<()> {
    match DirBuilder::new().mode(0o700).create(klasor) {
        Err(h) if h.kind() != ErrorKind::AlreadyExists => return Err(h),
        _ => {}
    }
    let bilgi = std::fs::symlink_metadata(klasor)?;
    if !bilgi.is_dir() || bilgi.uid() != sistem::kullanici_no() {
        return Err(io::Error::new(ErrorKind::PermissionDenied, "çalışma klasörü bu kullanıcının değil"));
    }
    std::fs::set_permissions(klasor, Permissions::from_mode(0o700))
}

/// Tek ajan kilidi. Başka ajan çalışıyorsa `None`.
pub fn kilit_al(klasor: &Path) -> io::Result<Option<File>> {
    let dosya = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(klasor.join("ajan.kilit"))?;
    Ok(sistem::kilitle(&dosya)?.then_some(dosya))
}

/// Yalnız ajanın kendi kullanıcısı bağlanabilir. Kimliği okunamayan ve root dahil başka kullanıcı reddedilir.
fn kabul_edilir(karsi: Option<u32>, kendi: u32) -> bool {
    karsi == Some(kendi)
}

struct Istemci {
    akis: UnixStream,
    artik: Vec<u8>,
    /// Artığın ilk oluştuğu an.
    gecikme: Option<Instant>,
}

impl Istemci {
    /// `false` dönerse bağlantı bitmiştir.
    fn yaz(&mut self, satir: &[u8]) -> bool {
        // Yarım kalan satır bitmeden yenisi eklenmez; arada kalan ölçüm atlanır.
        if self.artik.is_empty() {
            self.artik.extend_from_slice(satir);
        }
        while !self.artik.is_empty() {
            match self.akis.write(&self.artik) {
                Ok(0) => return false,
                Ok(n) => drop(self.artik.drain(..n)),
                Err(h) if h.kind() == ErrorKind::Interrupted => {}
                Err(h) if h.kind() == ErrorKind::WouldBlock => {
                    return self.gecikme.get_or_insert_with(Instant::now).elapsed() < YAZMA_SINIRI;
                }
                Err(_) => return false,
            }
        }
        self.gecikme = None;
        true
    }
}

pub struct Soket {
    dinleyici: UnixListener,
    yol: PathBuf,
    istemciler: Vec<Istemci>,
}

impl Soket {
    /// Yalnız kilit alındıktan sonra çağrılır: bulunan eski soket çökmeden kalmıştır.
    pub fn ac(yol: &Path) -> io::Result<Self> {
        match std::fs::symlink_metadata(yol) {
            Ok(b) if b.file_type().is_socket() => std::fs::remove_file(yol)?,
            Ok(_) => return Err(io::Error::new(ErrorKind::AlreadyExists, "soket yolunda başka bir dosya var")),
            Err(_) => {}
        }
        let dinleyici = UnixListener::bind(yol)?;
        std::fs::set_permissions(yol, Permissions::from_mode(0o600))?;
        dinleyici.set_nonblocking(true)?;
        Ok(Soket { dinleyici, yol: yol.to_owned(), istemciler: Vec::new() })
    }

    pub fn istemci_var(&self) -> bool {
        !self.istemciler.is_empty()
    }

    /// Beklenecek tanıtıcılar: önce dinleyici, sonra istemciler (yalnız kopma için).
    pub fn tanitici(&self) -> impl Iterator<Item = (RawFd, bool)> + '_ {
        let istemci = self.istemciler.iter().map(|i| (i.akis.as_raw_fd(), false));
        std::iter::once((self.dinleyici.as_raw_fd(), true)).chain(istemci)
    }

    /// `olaylar`, `tanitici` ile aynı sıradadır. Yeni istemciye ilk satır hemen yollanır.
    pub fn olaylari_isle(&mut self, olaylar: &[bool], ilk_satir: impl Fn() -> Option<Vec<u8>>) {
        let mut kopan = olaylar.iter().skip(1);
        self.istemciler.retain(|_| !kopan.next().copied().unwrap_or(false));
        if !olaylar.first().copied().unwrap_or(false) {
            return;
        }
        while let Ok((akis, _)) = self.dinleyici.accept() {
            if self.istemciler.len() >= EN_COK_ISTEMCI
                || !kabul_edilir(sistem::karsi_kullanici(&akis), sistem::kullanici_no())
                || akis.set_nonblocking(true).is_err()
                || sistem::gonderme_tamponu(&akis, ortak::EN_BUYUK_SATIR).is_err()
                // İstemciden veri beklenmez; okuma yönü kapatılır.
                || akis.shutdown(Shutdown::Read).is_err()
            {
                continue;
            }
            let mut yeni = Istemci { akis, artik: Vec::new(), gecikme: None };
            if ilk_satir().is_none_or(|s| yeni.yaz(&s)) {
                self.istemciler.push(yeni);
            }
        }
    }

    pub fn yayinla(&mut self, satir: &[u8]) {
        self.istemciler.retain_mut(|i| i.yaz(satir));
    }
}

impl Drop for Soket {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.yol);
    }
}

#[cfg(test)]
mod testler {
    use super::*;
    use crate::gecici::GeciciKlasor;
    use std::io::{BufRead, BufReader, Read};

    fn isle(s: &mut Soket, ilk: &[u8]) {
        let t: Vec<_> = s.tanitici().collect();
        let o = sistem::bekle(&t, Duration::from_millis(200));
        s.olaylari_isle(&o, || Some(ilk.to_vec()));
    }

    #[test]
    fn izinler_ve_satir_akisi() {
        let g = GeciciKlasor::yeni();
        let k = g.yol().join("panel");
        klasor_hazirla(&k).unwrap();
        let yol = k.join("ajan.sock");
        let mut s = Soket::ac(&yol).unwrap();
        let izin = |y: &Path| std::fs::metadata(y).unwrap().permissions().mode() & 0o777;
        assert_eq!((izin(&k), izin(&yol)), (0o700, 0o600));

        let mut okur = BufReader::new(UnixStream::connect(&yol).unwrap());
        isle(&mut s, b"bir\n");
        s.yayinla(b"iki\n");
        let mut metin = String::new();
        okur.read_line(&mut metin).unwrap();
        okur.read_line(&mut metin).unwrap();
        assert_eq!(metin, "bir\niki\n");

        drop(okur);
        isle(&mut s, b"");
        assert!(!s.istemci_var());
        drop(s);
        assert!(!yol.exists());
    }

    #[test]
    fn baska_kullanici_reddedilir() {
        assert!(kabul_edilir(Some(1000), 1000));
        for karsi in [None, Some(0), Some(1001), Some(u32::MAX)] {
            assert!(!kabul_edilir(karsi, 1000), "{karsi:?}");
        }
        // Kimlik çekirdekten gelir.
        let (a, _b) = UnixStream::pair().unwrap();
        assert_eq!(sistem::karsi_kullanici(&a), Some(sistem::kullanici_no()));
    }

    #[test]
    fn en_cok_sekiz_baglanti() {
        let g = GeciciKlasor::yeni();
        let yol = g.yol().join("s");
        let mut s = Soket::ac(&yol).unwrap();
        let mut hepsi: Vec<_> = (0..=EN_COK_ISTEMCI).map(|_| UnixStream::connect(&yol).unwrap()).collect();
        isle(&mut s, b"x\n");
        assert_eq!(s.istemciler.len(), EN_COK_ISTEMCI);
        // Fazla olan kapatılmıştır.
        assert_eq!(hepsi.pop().unwrap().read(&mut [0; 4]).unwrap(), 0);
    }

    #[test]
    fn okumayan_istemci_bekletmez_ve_atilir() {
        let g = GeciciKlasor::yeni();
        let yol = g.yol().join("s");
        let mut s = Soket::ac(&yol).unwrap();
        let _okumayan = UnixStream::connect(&yol).unwrap();
        isle(&mut s, b"x\n");
        let satir = vec![b'a'; ortak::EN_BUYUK_SATIR];
        let once = Instant::now();
        for _ in 0..20 {
            s.yayinla(&satir);
        }
        assert!(once.elapsed() < Duration::from_secs(1));
        let artik = s.istemciler[0].artik.len();
        assert!(artik > 0 && artik <= satir.len());
        // Süreyi beklemek yerine gecikme başlangıcı geriye alınır.
        s.istemciler[0].gecikme = Instant::now().checked_sub(YAZMA_SINIRI);
        s.yayinla(&satir);
        assert!(!s.istemci_var());
    }

    #[test]
    fn eski_soket_temizlenir_ikinci_kilit_alinmaz() {
        let g = GeciciKlasor::yeni();
        let yol = g.yol().join("s");
        // Dinleyici düşünce dosya kalır: çökmüş ajanın durumu.
        drop(UnixListener::bind(&yol).unwrap());
        assert!(yol.exists());
        Soket::ac(&yol).unwrap();
        std::fs::write(&yol, "belge").unwrap();
        assert!(Soket::ac(&yol).is_err());

        let ilk = kilit_al(g.yol()).unwrap();
        assert!(ilk.is_some());
        assert!(kilit_al(g.yol()).unwrap().is_none());
        drop(ilk);
        assert!(kilit_al(g.yol()).unwrap().is_some());
    }
}
