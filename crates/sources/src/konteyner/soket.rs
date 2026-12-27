//! Konteynerin adı, imajı ve durumu: yalnız yerel soketten, yalnız sabit tek istekle.
//!
//! Sokete erişim root yetkisine yakındır; bu yüzden çağıran bunu ancak kullanıcı ayardan açtıysa kullanır.
//! `DOCKER_HOST` okunmaz, TCP yoktur. Ortam değişkeni, etiket ve komut ayrıştırılıp saklanmaz.

use super::http::{govde_oku, HttpHatasi};
use ortak::kayit::temiz_ad;
use rustix::net::{self, AddressFamily, SocketAddrUnix, SocketFlags, SocketType};
use serde::Deserialize;
use std::io::{self, BufReader, ErrorKind, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::{Duration, Instant};

pub const DOCKER_SOKETI: &str = "/run/docker.sock";

const ISTEK: &[u8] = b"GET /containers/json HTTP/1.1\r\nHost: docker\r\nConnection: close\r\n\r\n";
const EN_BUYUK_GOVDE: usize = 4 * 1024 * 1024;
/// Bağlanmadan son bayta kadar toplam süre.
const SURE_SINIRI: Duration = Duration::from_secs(2);
const EN_COK_KONTEYNER: usize = 512;
const EN_UZUN_AD: usize = 256;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KonteynerBilgisi {
    /// `Konteyner::kimlik` ile eşleşir.
    pub kimlik: String,
    pub ad: Option<String>,
    pub imaj: String,
    pub durum: Durum,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Durum {
    Olusturuldu,
    Calisiyor,
    Duraklatildi,
    YenidenBasliyor,
    Kaldiriliyor,
    Durdu,
    Olu,
    /// Tanınmayan durumun ham adı.
    Diger(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoketHatasi {
    /// Soket yok ya da dinleyen yok.
    Yok,
    IzinYok,
    SureDoldu,
    CokBuyuk,
    HttpDurumu(u16),
    Bozuk,
}

impl From<HttpHatasi> for SoketHatasi {
    fn from(h: HttpHatasi) -> Self {
        match h {
            HttpHatasi::Durum(k) => SoketHatasi::HttpDurumu(k),
            HttpHatasi::CokBuyuk => SoketHatasi::CokBuyuk,
            HttpHatasi::Bozuk => SoketHatasi::Bozuk,
            HttpHatasi::SureDoldu => SoketHatasi::SureDoldu,
        }
    }
}

impl From<io::Error> for SoketHatasi {
    fn from(h: io::Error) -> Self {
        match h.kind() {
            ErrorKind::NotFound | ErrorKind::ConnectionRefused => SoketHatasi::Yok,
            ErrorKind::PermissionDenied => SoketHatasi::IzinYok,
            ErrorKind::TimedOut | ErrorKind::WouldBlock => SoketHatasi::SureDoldu,
            _ => SoketHatasi::Bozuk,
        }
    }
}

/// Çalışan konteynerler. En çok 2 saniye bekletir; arayüz iş parçacığından çağrılmamalı.
pub fn konteynerleri_oku(soket: &Path) -> Result<Vec<KonteynerBilgisi>, SoketHatasi> {
    sureyle_oku(soket, SURE_SINIRI)
}

fn sureyle_oku(soket: &Path, sure: Duration) -> Result<Vec<KonteynerBilgisi>, SoketHatasi> {
    let bitis = Instant::now() + sure;
    let mut akis = baglan(soket)?;
    akis.set_write_timeout(Some(sure))?;
    akis.write_all(ISTEK)?;
    let govde = govde_oku(&mut BufReader::new(SureliAkis { akis, bitis }), EN_BUYUK_GOVDE)?;
    liste_ayristir(&govde).ok_or(SoketHatasi::Bozuk)
}

/// Standart `connect`, kuyruğu dolu sokette süresiz bekler; burada hemen hata döner.
fn baglan(soket: &Path) -> io::Result<UnixStream> {
    let adres = SocketAddrUnix::new(soket)?;
    let bayrak = SocketFlags::CLOEXEC | SocketFlags::NONBLOCK;
    let fd = net::socket_with(AddressFamily::UNIX, SocketType::STREAM, bayrak, None)?;
    net::connect(&fd, &adres)?;
    let akis = UnixStream::from(fd);
    akis.set_nonblocking(false)?;
    Ok(akis)
}

/// Her okumada kalan süreyi uygular; bayt bayt yollayan karşı taraf da toplam süreyi aşamaz.
struct SureliAkis {
    akis: UnixStream,
    bitis: Instant,
}

impl Read for SureliAkis {
    fn read(&mut self, tampon: &mut [u8]) -> io::Result<usize> {
        let kalan = self.bitis.saturating_duration_since(Instant::now());
        if kalan.is_zero() {
            return Err(ErrorKind::TimedOut.into());
        }
        self.akis.set_read_timeout(Some(kalan))?;
        self.akis.read(tampon)
    }
}

/// Yalnız gereken alanlar tanımlı; serde gerisini (Labels, Command, Mounts...) saklamadan geçer.
#[derive(Deserialize)]
struct HamKonteyner {
    #[serde(rename = "Id")]
    kimlik: String,
    #[serde(rename = "Names", default)]
    adlar: Option<Vec<String>>,
    #[serde(rename = "Image", default)]
    imaj: String,
    #[serde(rename = "State", default)]
    durum: String,
}

fn liste_ayristir(govde: &[u8]) -> Option<Vec<KonteynerBilgisi>> {
    let ham: Vec<HamKonteyner> = serde_json::from_slice(govde).ok()?;
    let bilgi = |h: HamKonteyner| KonteynerBilgisi {
        ad: h.adlar.unwrap_or_default().first().map(|a| temiz_ad(a.trim_start_matches('/'), EN_UZUN_AD)),
        imaj: temiz_ad(&h.imaj, EN_UZUN_AD),
        durum: durum_coz(&h.durum),
        kimlik: h.kimlik,
    };
    Some(ham.into_iter().filter(|h| super::kimlik_mi(&h.kimlik)).take(EN_COK_KONTEYNER).map(bilgi).collect())
}

fn durum_coz(s: &str) -> Durum {
    match s {
        "created" => Durum::Olusturuldu,
        "running" => Durum::Calisiyor,
        "paused" => Durum::Duraklatildi,
        "restarting" => Durum::YenidenBasliyor,
        "removing" => Durum::Kaldiriliyor,
        "exited" => Durum::Durdu,
        "dead" => Durum::Olu,
        diger => Durum::Diger(temiz_ad(diger, 32)),
    }
}

#[cfg(test)]
mod testler {
    use super::*;
    use crate::sahte::SahteAgac;
    use std::os::unix::net::UnixListener;
    use std::thread::{self, JoinHandle};

    /// Tek bağlantı kabul eder, isteği okur, parçaları `ara` bekleyerek yollar; aldığı isteği döndürür.
    fn sunucu(a: &SahteAgac, parcalar: Vec<Vec<u8>>, ara: Duration) -> JoinHandle<Vec<u8>> {
        let dinleyici = UnixListener::bind(a.kok().join("s")).unwrap();
        thread::spawn(move || {
            let (mut akis, _) = dinleyici.accept().unwrap();
            let mut istek = Vec::new();
            let mut b = [0];
            while !istek.ends_with(b"\r\n\r\n") && akis.read(&mut b).unwrap() == 1 {
                istek.push(b[0]);
            }
            for p in parcalar {
                if akis.write_all(&p).is_err() {
                    break;
                }
                thread::sleep(ara);
            }
            istek
        })
    }

    fn ornek() -> String {
        format!(
            r#"[{{"Id":"{}","Names":["/web\u0007"],"Image":"nginx:1","State":"running","Command":"x --parola=GIZLI",
                "Labels":{{"anahtar":"GIZLI"}},"Env":["P=GIZLI"]}},
               {{"Id":"{}","Names":null,"State":"yeni"}},{{"Id":"kısa","Image":"x"}}]"#,
            "a".repeat(64),
            "b".repeat(64)
        )
    }

    #[test]
    fn sabit_istek_ve_iki_govde_bicimi() {
        let g = ornek();
        let duz = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{g}", g.len());
        let (bas, son) = g.as_bytes().split_at(40);
        let mut parcali = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n".to_vec();
        for p in [bas, son] {
            parcali.extend(format!("{:x}\r\n", p.len()).bytes());
            parcali.extend(p);
            parcali.extend(b"\r\n");
        }
        parcali.extend(b"0\r\n\r\n");
        for yanit in [duz.into_bytes(), parcali] {
            let a = SahteAgac::yeni();
            // Yanıt küçük lokmalarla gelse de birleşir.
            let s = sunucu(&a, yanit.chunks(97).map(<[u8]>::to_vec).collect(), Duration::from_millis(1));
            let liste = konteynerleri_oku(&a.kok().join("s")).unwrap();
            assert_eq!(s.join().unwrap(), ISTEK);
            assert_eq!(liste.len(), 2);
            assert_eq!((liste[0].ad.as_deref(), liste[0].imaj.as_str()), (Some("web"), "nginx:1"));
            assert_eq!((&liste[0].durum, &liste[1].durum), (&Durum::Calisiyor, &Durum::Diger("yeni".into())));
            assert_eq!(liste[1].ad, None);
            assert!(!format!("{liste:?}").contains("GIZLI"));
        }
    }

    #[test]
    fn sessiz_ve_damla_damla_yollayan_sunucu_sureyi_asamaz() {
        let damla = b"HTTP/1.1 200 OK\r\n".iter().cycle().take(200).map(|b| vec![*b]).collect();
        for parcalar in [vec![Vec::new()], damla] {
            let a = SahteAgac::yeni();
            let s = sunucu(&a, parcalar, Duration::from_millis(20));
            let bas = Instant::now();
            let sonuc = sureyle_oku(&a.kok().join("s"), Duration::from_millis(150));
            // Sessiz sunucu bağlantıyı erken kapatırsa yanıt yarım sayılır.
            assert!(matches!(sonuc, Err(SoketHatasi::SureDoldu | SoketHatasi::Bozuk)), "{sonuc:?}");
            assert!(bas.elapsed() < Duration::from_secs(2));
            s.join().unwrap();
        }
    }

    #[test]
    fn kabul_etmeyen_dolu_soket_bekletmez() {
        let a = SahteAgac::yeni();
        let yol = a.kok().join("s");
        let _dinleyici = UnixListener::bind(&yol).unwrap();
        let bas = Instant::now();
        // Bağlanır ama yanıt gelmez.
        assert_eq!(sureyle_oku(&yol, Duration::from_millis(100)), Err(SoketHatasi::SureDoldu));

        // Kuyruğu bir kişilik soket: ikinci bağlantı beklemeden hata alır.
        let yol = a.kok().join("dar");
        let fd = net::socket(AddressFamily::UNIX, SocketType::STREAM, None).unwrap();
        net::bind(&fd, &SocketAddrUnix::new(&yol).unwrap()).unwrap();
        net::listen(&fd, 0).unwrap();
        let _ilk = baglan(&yol).unwrap();
        assert_eq!(baglan(&yol).unwrap_err().kind(), ErrorKind::WouldBlock);
        assert!(bas.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn hata_turleri() {
        let a = SahteAgac::yeni();
        assert_eq!(konteynerleri_oku(&a.kok().join("yok")), Err(SoketHatasi::Yok));
        assert_eq!(konteynerleri_oku(Path::new(&"u".repeat(300))), Err(SoketHatasi::Bozuk));
        let s = sunucu(&a, vec![b"HTTP/1.1 500 X\r\n\r\n".to_vec()], Duration::ZERO);
        assert_eq!(konteynerleri_oku(&a.kok().join("s")), Err(SoketHatasi::HttpDurumu(500)));
        s.join().unwrap();
    }

    #[test]
    fn bozuk_json() {
        assert_eq!(liste_ayristir(b"[]"), Some(vec![]));
        for g in [&b""[..], b"{}", b"[{\"Id\":5}]", b"\xff", "[".repeat(100_000).as_bytes()] {
            assert_eq!(liste_ayristir(g), None);
        }
    }
}
