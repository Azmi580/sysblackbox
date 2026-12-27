//! Gerçek ajan, eksik ortamda: hata çıktısı yazılamazken ve çalışma klasörü yokken durmamalı, ağ açmamalı.
//! Kendi geçici klasöründe çalışır; kullanıcının oturumuna ve ekran kartına dokunmaz.

use std::fs::OpenOptions;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

struct Ajan {
    surec: Child,
    klasor: PathBuf,
}

impl Ajan {
    /// Çalışma klasörü verilmez. Hata çıktısı hep dolu olan `/dev/full`e gider.
    fn baslat(ad: &str) -> Self {
        let klasor = std::env::temp_dir().join(format!("sysblackbox-ortam-{ad}-{}", std::process::id()));
        std::fs::create_dir_all(klasor.join(".config/sysblackbox")).unwrap();
        std::fs::write(klasor.join(".config/sysblackbox/ayar.yaml"), "ust_bar: {gpu_goster: false}\n").unwrap();
        let surec = Command::new(env!("CARGO_BIN_EXE_sysblackbox-agent"))
            .env_clear()
            .env("HOME", &klasor)
            .env("TMPDIR", &klasor)
            .env("DBUS_SESSION_BUS_ADDRESS", format!("unix:path={}/yok", klasor.display()))
            .stdout(Stdio::null())
            .stderr(OpenOptions::new().write(true).open("/dev/full").unwrap())
            .spawn()
            .unwrap();
        Ajan { surec, klasor }
    }

    fn soketler(&self) -> Vec<String> {
        let fdler = std::fs::read_dir(format!("/proc/{}/fd", self.surec.id())).unwrap();
        fdler
            .flatten()
            .filter_map(|f| std::fs::read_link(f.path()).ok())
            .filter_map(|h| Some(h.to_str()?.strip_prefix("socket:[")?.strip_suffix(']')?.to_owned()))
            .collect()
    }
}

impl Drop for Ajan {
    fn drop(&mut self) {
        let _ = self.surec.kill();
        let _ = self.surec.wait();
        let _ = std::fs::remove_dir_all(&self.klasor);
    }
}

/// `/proc/net` tablosunda bu soketlerden biri var mı?
fn tabloda(tablo: &str, soketler: &[String]) -> bool {
    let metin = std::fs::read_to_string(format!("/proc/net/{tablo}")).unwrap_or_default();
    metin.lines().any(|s| s.split_whitespace().any(|p| soketler.iter().any(|i| i == p)))
}

/// Dinlenen Unix soketinin bayrağı `00010000`dır (`__SO_ACCEPTCON`).
fn dinliyor(soketler: &[String]) -> bool {
    let metin = std::fs::read_to_string("/proc/net/unix").unwrap();
    metin.lines().any(|s| s.contains(" 00010000 ") && s.split_whitespace().any(|p| soketler.iter().any(|i| i == p)))
}

#[test]
fn yazilamayan_hata_ciktisi_ajani_durdurmaz_ag_acilmaz() {
    let mut a = Ajan::baslat("stderr");
    // "Çalışma klasörü yok" ve "üst bara bağlanılamadı" iletileri bu sürede yazılmaya çalışılır.
    for _ in 0..8 {
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(a.surec.try_wait().unwrap(), None, "ajan durdu");
        let soketler = a.soketler();
        for tablo in ["tcp", "tcp6", "udp", "udp6", "udplite", "raw", "raw6", "packet"] {
            assert!(!tabloda(tablo, &soketler), "{tablo} soketi açıldı");
        }
        // Çalışma klasörü yokken başka yerde soket dinlenmez.
        assert!(!dinliyor(&soketler), "Unix soketi dinleniyor");
    }
    // Ajan ana döngüsünde: kapanma isteğine yanıt verir.
    assert!(Command::new("kill").arg(a.surec.id().to_string()).status().unwrap().success());
    assert!(a.surec.wait().unwrap().success());
}

/// `crates/*/src` altındaki Rust dosyaları.
fn kaynaklar(klasor: &Path, liste: &mut Vec<(PathBuf, String)>) {
    for g in std::fs::read_dir(klasor).unwrap().flatten() {
        let yol = g.path();
        if yol.is_dir() {
            kaynaklar(&yol, liste);
        } else if yol.extension().is_some_and(|u| u == "rs") {
            let metin = std::fs::read_to_string(&yol).unwrap();
            liste.push((yol, metin));
        }
    }
}

fn butun_kaynaklar() -> Vec<(PathBuf, String)> {
    let mut liste = Vec::new();
    for g in std::fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("..")).unwrap().flatten() {
        if g.path().join("src").is_dir() {
            kaynaklar(&g.path().join("src"), &mut liste);
        }
    }
    assert!(liste.iter().any(|(y, _)| y.ends_with("pencere/src/main.rs")));
    liste
}

/// Pencere ekransız denenemez; kaynakta ağ soketi, bağımlılıklarda ağ istemcisi olmadığına bakılır.
#[test]
fn kaynakta_ve_bagimliliklarda_ag_yok() {
    const YASAK: [&str; 9] = [
        "TcpStream", "TcpListener", "UdpSocket", "ToSocketAddrs", "AF_INET", "AF_PACKET", "AddressFamily::INET", "SocketAddrV4",
        "SocketAddrV6",
    ];
    for (yol, metin) in butun_kaynaklar() {
        for y in YASAK {
            assert!(!metin.contains(y), "{}: {y}", yol.display());
        }
    }
    let kilit = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.lock")).unwrap();
    for p in ["reqwest", "hyper", "ureq", "curl", "curl-sys", "isahc", "attohttpc", "rustls", "native-tls", "openssl", "soup3"] {
        assert!(!kilit.contains(&format!("name = \"{p}\"\n")), "{p}");
    }
}

#[test]
fn nvml_yalniz_sabit_adla_yuklenir() {
    let kaynaklar = butun_kaynaklar();
    let cagrilar: Vec<&str> =
        kaynaklar.iter().flat_map(|(_, m)| m.lines()).filter(|s| s.contains("dlopen(") || s.contains("dlmopen(")).collect();
    assert_eq!(cagrilar.len(), 1, "{cagrilar:?}");
    assert!(cagrilar[0].contains("dlopen(KITAPLIK.as_ptr(),"), "{}", cagrilar[0]);
    let sabitler: Vec<&str> = kaynaklar.iter().flat_map(|(_, m)| m.lines()).filter(|s| s.contains("const KITAPLIK")).collect();
    // Adda `/` yoktur: yükleyici yalnız sistemin kütüphane yollarına bakar.
    assert_eq!(sabitler, ["const KITAPLIK: &CStr = c\"libnvidia-ml.so.1\";"]);
}
