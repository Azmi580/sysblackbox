//! Gerçek Unix soketi, gerçek saat, sahte sayaç.

mod ortak;

use ortak::Agac;
use std::io::{ErrorKind, Read, Write};
use std::os::fd::OwnedFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{sleep, spawn, JoinHandle};
use std::time::{Duration, Instant};
use watt_servisi::{servis, Istemci};

const P0: &str = "intel-rapl:0";
const BOSTA: Duration = Duration::from_millis(1500);

struct Duzen {
    agac: Arc<Agac>,
    soket: PathBuf,
    servis: JoinHandle<std::io::Result<()>>,
    dur: Arc<AtomicBool>,
    ilerleten: Option<JoinHandle<()>>,
}

impl Duzen {
    /// Sayaç yaklaşık 50 W hızla ilerler.
    fn kur() -> Self {
        let agac = Arc::new(Agac::yeni());
        agac.alan(P0, "package-0", 1);
        let soket = agac.kok().join("soket");
        let dinleyici = UnixListener::bind(&soket).unwrap();
        let (a, dur) = (agac.clone(), Arc::new(AtomicBool::new(false)));
        let d = dur.clone();
        let ilerleten = Some(spawn(move || {
            let bas = Instant::now();
            while !d.load(Ordering::Relaxed) {
                a.enerji(P0, 1 + bas.elapsed().as_micros() as u64 * 50);
                sleep(Duration::from_millis(5));
            }
        }));
        let a = agac.clone();
        let servis = spawn(move || servis::calis(&dinleyici, a.kok(), BOSTA));
        Duzen { agac, soket, servis, dur, ilerleten }
    }

    fn baglan(&self) -> UnixStream {
        let s = UnixStream::connect(&self.soket).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        s
    }
}

impl Drop for Duzen {
    fn drop(&mut self) {
        self.dur.store(true, Ordering::Relaxed);
        let _ = self.ilerleten.take().map(JoinHandle::join);
        // Servis iş parçacığı ağacı hâlâ tutuyor olabilir; klasör burada silinir.
        let _ = std::fs::remove_dir_all(self.agac.kok());
    }
}

fn satir(s: &mut UnixStream) -> Option<String> {
    let mut m = String::new();
    let mut b = [0];
    while s.read(&mut b).ok()? == 1 {
        if b[0] == b'\n' {
            return Some(m);
        }
        m.push(b[0] as char);
    }
    None
}

fn bekle(mut kosul: impl FnMut() -> bool) -> bool {
    let bitis = Instant::now() + Duration::from_secs(6);
    while Instant::now() < bitis {
        if kosul() {
            return true;
        }
        sleep(Duration::from_millis(20));
    }
    false
}

#[test]
fn istemci_degeri_alir_servis_bosta_kapanir() {
    let d = Duzen::kur();
    let mut i = Istemci::adresle(&d.soket);
    assert_eq!(i.oku(), None, "ilk ortalama bir saniye sürer");
    let mut son = None;
    assert!(bekle(|| {
        son = i.oku();
        son.is_some()
    }));
    assert!((40..=60).contains(&son.unwrap()), "{son:?}");
    drop(i);
    assert!(bekle(|| d.servis.is_finished()), "istemcisiz servis kapanmadı");
}

#[test]
fn deger_saniyede_birden_sik_gelmez_ve_yalniz_rakamdir() {
    let d = Duzen::kur();
    let mut s = d.baglan();
    satir(&mut s).unwrap();
    let bas = Instant::now();
    for _ in 0..3 {
        let m = satir(&mut s).unwrap();
        assert!(!m.is_empty() && m.bytes().all(|b| b.is_ascii_digit()), "{m}");
    }
    // Okuyucunun uyanma gecikmesi için küçük pay.
    assert!(bas.elapsed() >= Duration::from_millis(2900), "{:?}", bas.elapsed());
}

#[test]
fn surekli_baglanip_kopmak_degeri_hizlandirmaz() {
    let d = Duzen::kur();
    let bas = Instant::now();
    let mut gelen = 0;
    while bas.elapsed() < Duration::from_millis(2500) {
        let mut s = d.baglan();
        s.set_read_timeout(Some(Duration::from_millis(30))).unwrap();
        gelen += usize::from(satir(&mut s).is_some());
    }
    assert!(gelen <= 2, "{gelen}");
}

#[test]
fn istemcinin_yazdigi_alinmaz_ve_sinir_asilamaz() {
    let d = Duzen::kur();
    let mut kalan: Vec<_> = (0..4).map(|_| d.baglan()).collect();
    let mut fazla = d.baglan();
    assert_eq!(satir(&mut fazla), None, "beşinci bağlantı kapatılmalı");
    assert!(satir(&mut kalan[0]).is_some());
    let h = kalan[0].write(b"energy_uj\n").unwrap_err();
    assert_eq!(h.kind(), ErrorKind::BrokenPipe);
    assert!(satir(&mut kalan[1]).is_some());
}

#[test]
fn kaynak_yoksa_baglanti_kapanir() {
    let d = Duzen::kur();
    d.agac.sil("intel-rapl:0/name");
    assert_eq!(satir(&mut d.baglan()), None);
}

#[test]
fn dolu_kuyruk_cagirani_bekletmez() {
    let a = Agac::yeni();
    let yol = a.kok().join("soket");
    let dinleyici = UnixListener::bind(&yol).unwrap();
    // Kuyruk en küçüğe indirilir; kabul edilmeyen tek bağlantı onu doldurur.
    rustix::net::listen(&dinleyici, 0).unwrap();
    let _bekleyen = UnixStream::connect(&yol).unwrap();
    let (yolla, al) = std::sync::mpsc::channel();
    spawn(move || {
        let mut i = Istemci::adresle(&yol);
        let _ = yolla.send([i.oku(), i.oku()]);
    });
    assert_eq!(al.recv_timeout(Duration::from_secs(2)), Ok([None, None]), "bağlantı çağıranı durdurdu");
}

#[test]
fn servis_yoksa_none() {
    let a = Agac::yeni();
    assert_eq!(Istemci::adresle(&a.kok().join("yok")).oku(), None);
}

#[test]
fn ikili_soketi_standart_girdiden_alir() {
    let ikili = env!("CARGO_BIN_EXE_sysblackbox-watt");
    let elle = Command::new(ikili).stdin(Stdio::null()).output().unwrap();
    assert_eq!(elle.status.code(), Some(1));

    let a = Agac::yeni();
    let yol = a.kok().join("soket");
    let dinleyici = UnixListener::bind(&yol).unwrap();
    let mut surec = Command::new(ikili).stdin(OwnedFd::from(dinleyici)).spawn().unwrap();
    let mut s = UnixStream::connect(&yol).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    // Yetki varsa değer, yoksa kapanan bağlantı gelir; ikisinde de askıda kalmaz.
    let sonuc = s.read(&mut [0; 16]);
    surec.kill().unwrap();
    surec.wait().unwrap();
    assert!(sonuc.is_ok(), "{sonuc:?}");
}
