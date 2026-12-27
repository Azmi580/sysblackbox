//! Gerçek ajan, gerçek D-Bus: veri yolu ölüp dönünce ögeler yeniden kaydolmalı; pencere kurulu değilken menü
//! değerleri göstermeli.
//! Kendi veri yolunu kurar; kullanıcının oturumuna dokunmaz.

use std::fs::File;
use std::io::{BufRead, BufReader};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// Düşünce süreci kapatır.
struct Surec(Child);

impl Drop for Surec {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct Gecici(PathBuf);

impl Drop for Gecici {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn veri_yolu(klasor: &Path) -> Option<Surec> {
    let soket = klasor.join("yol");
    let _ = std::fs::remove_file(&soket);
    let ayar = klasor.join("yol.conf");
    let adres = format!("unix:path={}", soket.display());
    let icerik = format!(
        "<busconfig><type>session</type><listen>{adres}</listen><policy context=\"default\">\
         <allow send_destination=\"*\" eavesdrop=\"true\"/><allow eavesdrop=\"true\"/><allow own=\"*\"/>\
         </policy></busconfig>"
    );
    std::fs::write(&ayar, icerik).unwrap();
    let komut = Command::new("dbus-daemon").arg("--nofork").arg(format!("--config-file={}", ayar.display())).spawn();
    let surec = Surec(komut.ok()?);
    bekle("veri yolu", || soket.exists().then_some(()));
    Some(surec)
}

fn sor(adres: &str, girdiler: &[&str]) -> String {
    let cikti = Command::new("dbus-send").arg(format!("--bus={adres}")).arg("--print-reply").args(girdiler).output();
    String::from_utf8_lossy(&cikti.unwrap().stdout).into_owned()
}

/// Kayıtlı ögelerin kimlikleri.
fn ogeler(adres: &str) -> Vec<String> {
    kayitlar(adres).into_iter().map(|(_, kimlik)| kimlik).collect()
}

/// (D-Bus adı, kimlik)
fn kayitlar(adres: &str) -> Vec<(String, String)> {
    let adlar = sor(adres, &["--dest=org.freedesktop.DBus", "/", "org.freedesktop.DBus.ListNames"]);
    let tirnakli = |m: &str| m.split('"').nth(1).map(str::to_owned);
    adlar
        .lines()
        .filter_map(tirnakli)
        .filter(|a| a.starts_with("org.kde.StatusNotifierItem-"))
        .filter_map(|ad| {
            let ozellik = ["string:org.kde.StatusNotifierItem", "string:Id"];
            let hedef = format!("--dest={ad}");
            let yontem = "org.freedesktop.DBus.Properties.Get";
            let kimlik = tirnakli(&sor(adres, &[&hedef, "/StatusNotifierItem", yontem, ozellik[0], ozellik[1]]))?;
            Some((ad, kimlik))
        })
        .collect()
}

fn bekle<T>(ne: &str, mut dene: impl FnMut() -> Option<T>) -> T {
    let bitis = Instant::now() + Duration::from_secs(40);
    loop {
        if let Some(t) = dene() {
            return t;
        }
        assert!(Instant::now() < bitis, "{ne} zamanında olmadı");
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[test]
fn veri_yolu_olup_donunce_ogeler_yeniden_kaydolur() {
    let g = Gecici(std::env::temp_dir().join(format!("sysblackbox-dbus-{}", std::process::id())));
    std::fs::create_dir(&g.0).unwrap();
    let Some(yol) = veri_yolu(&g.0) else {
        eprintln!("dbus-daemon yok, deneme atlandı");
        return;
    };
    let adres = format!("unix:path={}", g.0.join("yol").display());
    let ajan = Command::new(env!("CARGO_BIN_EXE_sysblackbox-agent"))
        .env("DBUS_SESSION_BUS_ADDRESS", &adres)
        .env("XDG_RUNTIME_DIR", &g.0)
        .env("XDG_STATE_HOME", &g.0)
        .env("XDG_CONFIG_HOME", &g.0)
        .stderr(File::create(g.0.join("hata")).unwrap())
        .spawn();
    let mut ajan = Surec(ajan.unwrap());
    let islemci = |o: &[String]| o.iter().any(|k| k == "sysblackbox-cpu");
    bekle("ilk kayıt", || Some(ogeler(&adres)).filter(|o| islemci(o)));

    drop(yol);
    let hata = || std::fs::read_to_string(g.0.join("hata")).unwrap();
    bekle("kopmanın anlaşılması", || hata().contains("bağlantısı koptu").then_some(()));
    // Yol yokken de ölçüm sürer: soketten yeni satır akar.
    let soket = UnixStream::connect(g.0.join("sysblackbox/ajan.sock")).unwrap();
    soket.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let zamanlar: Vec<String> = BufReader::new(soket).lines().take(3).map(|s| s.unwrap()).collect();
    assert!(zamanlar.len() == 3 && zamanlar[1] != zamanlar[2]);
    let _yeni_yol = veri_yolu(&g.0).unwrap();
    bekle("yeniden kayıt", || Some(ogeler(&adres)).filter(|o| islemci(o)));
    assert!(ajan.0.try_wait().unwrap().is_none());
    assert!(!hata().contains("panicked"), "{}", hata());
}

#[test]
fn pencere_yokken_menu_degerleri_gosterir() {
    if Path::new("/usr/bin/sysblackbox").exists() {
        eprintln!("pencere kurulu, deneme atlandı");
        return;
    }
    let g = Gecici(std::env::temp_dir().join(format!("sysblackbox-menu-{}", std::process::id())));
    std::fs::create_dir(&g.0).unwrap();
    let Some(_yol) = veri_yolu(&g.0) else {
        eprintln!("dbus-daemon yok, deneme atlandı");
        return;
    };
    let adres = format!("unix:path={}", g.0.join("yol").display());
    // Derleme klasöründe ajanın yanında pencere de olabilir; ajan tek başına bir klasöre kopyalanır.
    let ajan = g.0.join("sysblackbox-agent");
    std::fs::copy(env!("CARGO_BIN_EXE_sysblackbox-agent"), &ajan).unwrap();
    std::fs::create_dir(g.0.join("sysblackbox.d")).unwrap();
    let baslat = || {
        Command::new(&ajan)
            .env("DBUS_SESSION_BUS_ADDRESS", &adres)
            .envs(["XDG_RUNTIME_DIR", "XDG_STATE_HOME", "XDG_CONFIG_HOME"].map(|a| (a, g.0.join("sysblackbox.d"))))
            .env("LC_ALL", "C.UTF-8")
            .stderr(Stdio::null())
            .spawn()
    };
    let _ajan = Surec(baslat().unwrap());
    let ad = bekle("kayıt", || kayitlar(&adres).into_iter().find(|(_, k)| k == "sysblackbox-cpu")).0;
    let hedef = format!("--dest={ad}");
    let menu = || {
        // Masaüstünün yaptığı sıra: menü açılırken haber verilir, sonra yerleşim okunur.
        sor(&adres, &[&hedef, "/MenuBar", "com.canonical.dbusmenu.AboutToShow", "int32:0"]);
        let yontem = "com.canonical.dbusmenu.GetLayout";
        sor(&adres, &[&hedef, "/MenuBar", yontem, "int32:0", "int32:-1", "array:string:label,enabled"])
    };
    let m = menu();
    assert!(m.contains("Processor: usage ") && m.contains("Memory: usage ") && !m.contains("Open panel"), "{m}");
    // Çift tık ajanı düşürmez, süreç açmaz.
    sor(&adres, &[&hedef, "/StatusNotifierItem", "org.kde.StatusNotifierItem.Activate", "int32:0", "int32:0"]);

    std::fs::write(g.0.join("sysblackbox"), "").unwrap();
    let m = menu();
    assert!(m.contains("Open panel") && !m.contains("Memory: usage "), "{m}");
}

/// Oturum kapanışı: veri yolu ile ajan aynı anda kapanır. ksni, tutamacı kapatılmadan bırakılan ögede
/// veri yolu da gitmişse panikler; ajan ögelerini önce kapatmalı.
#[test]
fn veri_yoluyla_birlikte_kapanirken_paniklemez() {
    for (tur, once_yol) in [true, false, true, false, true, false].into_iter().enumerate() {
        let g = Gecici(std::env::temp_dir().join(format!("sysblackbox-kapanis-{}-{tur}", std::process::id())));
        std::fs::create_dir(&g.0).unwrap();
        let Some(yol) = veri_yolu(&g.0) else {
            eprintln!("dbus-daemon yok, deneme atlandı");
            return;
        };
        let adres = format!("unix:path={}", g.0.join("yol").display());
        let ajan = Command::new(env!("CARGO_BIN_EXE_sysblackbox-agent"))
            .env("DBUS_SESSION_BUS_ADDRESS", &adres)
            .envs(["XDG_RUNTIME_DIR", "XDG_STATE_HOME", "XDG_CONFIG_HOME"].map(|a| (a, &g.0)))
            .stderr(File::create(g.0.join("hata")).unwrap())
            .spawn();
        let mut ajan = Surec(ajan.unwrap());
        bekle("kayıt", || ogeler(&adres).iter().any(|k| k == "sysblackbox-cpu").then_some(()));
        let kapat = || Command::new("kill").args(["-TERM", &ajan.0.id().to_string()]).status().unwrap();
        if once_yol {
            drop(yol);
            kapat();
        } else {
            kapat();
            drop(yol);
        }
        let durum = ajan.0.wait().unwrap();
        let hata = std::fs::read_to_string(g.0.join("hata")).unwrap();
        assert!(durum.success() && !hata.contains("panicked"), "yol önce: {once_yol}, {durum}\n{hata}");
    }
}
