//! Gerçek köprü ve gerçek ROS 2 ile deneme. Kendi domain'ini kullanır, yalnız bu makinede konuşur.
//!
//! `cargo test -p robotik --test canli_ros2 -- --ignored --nocapture`

use robotik::sozlesme::{Kesinlik, OlcumDurumu, YasDurumu};
use robotik::{ros_var_mi, Ayar, Durum, Goruntu, Kopru};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

const ORTAM: [(&str, &str); 2] = [("ROS_DOMAIN_ID", "89"), ("ROS_LOCALHOST_ONLY", "1")];

struct Yayinci(Child);

impl Drop for Yayinci {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn bekle(k: &Kopru, sn: u64, kosul: impl Fn(&Goruntu) -> bool) -> Arc<Goruntu> {
    let son = Instant::now() + Duration::from_secs(sn);
    loop {
        let g = k.goruntu();
        if kosul(&g) {
            return g;
        }
        assert!(Instant::now() < son, "beklenen durum gelmedi: {g:?}\n{}", k.hata_ciktisi());
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Bu testin başlattığı köprü süreçleri.
fn kopru_cocuklari() -> Vec<PathBuf> {
    let ben = std::process::id().to_string();
    let cocuk_mu = |p: &PathBuf| {
        let stat = std::fs::read_to_string(p.join("stat")).unwrap_or_default();
        let ata = stat.rsplit(") ").next().and_then(|s| s.split(' ').nth(1).map(str::to_owned));
        let ad = std::fs::read(p.join("cmdline")).unwrap_or_default();
        ata.as_deref() == Some(&ben) && (ad.is_empty() || String::from_utf8_lossy(&ad).contains("ros2/bridge.py"))
    };
    std::fs::read_dir("/proc").unwrap().flatten().map(|g| g.path()).filter(cocuk_mu).collect()
}

#[test]
#[ignore = "kurulu ROS 2 gerekir"]
fn gercek_kopru() {
    assert!(ros_var_mi());
    let yayinci = Command::new("/bin/bash")
        .args(["-c", "for s in /opt/ros/*/setup.bash; do . \"$s\"; done; exec python3 \"$0\" \"$@\""])
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ros/tests/helpers/publisher_ros2.py"))
        .args(["ayarli", "/robotik_deneme", "yayinci", "nokta", "20"])
        .envs(ORTAM)
        .stdin(Stdio::null())
        .spawn()
        .unwrap();
    let _yayinci = Yayinci(yayinci);

    let ortam = ORTAM.map(|(a, d)| (a.to_owned(), d.to_owned())).to_vec();
    let k = Kopru::yeni(Ayar { ortam, ..Ayar::default() });
    k.izle("/robotik_deneme/nokta").unwrap();
    k.baslat();
    let bas = Instant::now();
    let g = bekle(&k, 30, |g| g.durum == Durum::Calisiyor);
    println!("hazır: {:?}, {:?}", bas.elapsed(), g.ros);
    assert_eq!(g.ros.as_ref().unwrap().domain, Some(89));

    let g = bekle(&k, 30, |g| {
        let olcum = g.izlenenler[0].olcum.as_ref();
        olcum.is_some_and(|o| o.durum == OlcumDurumu::Olculuyor && o.mesaj_sayisi > 100)
    });
    let o = g.izlenenler[0].olcum.as_ref().unwrap();
    println!("{o:?}\nköprünün yükü: {:?}", g.yuk);
    assert!((o.hz.unwrap() - 20.0).abs() < 2.0 && o.yas_durumu == Some(YasDurumu::Tamam));
    let d = g.dugumler.iter().find(|d| d.tam_ad() == "/robotik_deneme/yayinci").expect("node listede");
    assert_eq!((d.pid, d.kesinlik), (Some(_yayinci.0.id()), Kesinlik::Kesin));
    assert!(g.topicler.iter().any(|t| t.ad == "/robotik_deneme/nokta" && t.yayinci_sayisi == 1));
    assert_eq!(g.atilan_satir, 0);

    assert_eq!(kopru_cocuklari().len(), 1);
    let bas = Instant::now();
    drop(k);
    println!("kapanma: {:?}", bas.elapsed());
    assert_eq!(kopru_cocuklari(), Vec::<PathBuf>::new());
}
