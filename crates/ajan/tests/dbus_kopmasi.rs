//! Oturum D-Bus'ı ölüp aynı adreste geri gelince üst bar ögeleri yeniden kaydolmalı.
//! Kendi veri yolunu kurar; kullanıcının oturumuna dokunmaz.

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
            tirnakli(&sor(adres, &[&hedef, "/StatusNotifierItem", yontem, ozellik[0], ozellik[1]]))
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
    let g = Gecici(std::env::temp_dir().join(format!("sistem-paneli-dbus-{}", std::process::id())));
    std::fs::create_dir(&g.0).unwrap();
    let Some(yol) = veri_yolu(&g.0) else {
        eprintln!("dbus-daemon yok, deneme atlandı");
        return;
    };
    let adres = format!("unix:path={}", g.0.join("yol").display());
    let ajan = Command::new(env!("CARGO_BIN_EXE_sistem-paneli-ajan"))
        .env("DBUS_SESSION_BUS_ADDRESS", &adres)
        .env("XDG_RUNTIME_DIR", &g.0)
        .env("XDG_STATE_HOME", &g.0)
        .env("XDG_CONFIG_HOME", &g.0)
        .stderr(Stdio::null())
        .spawn();
    let _ajan = Surec(ajan.unwrap());
    let islemci = |o: &[String]| o.iter().any(|k| k == "sistem-paneli-cpu");
    bekle("ilk kayıt", || Some(ogeler(&adres)).filter(|o| islemci(o)));

    drop(yol);
    let _yeni_yol = veri_yolu(&g.0).unwrap();
    bekle("yeniden kayıt", || Some(ogeler(&adres)).filter(|o| islemci(o)));
}
