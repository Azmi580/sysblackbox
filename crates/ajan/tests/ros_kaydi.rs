//! Gerçek ajan, gerçek köprü ve gerçek ROS 2 ile kara kutu denemesi. Kendi klasörlerini, veri yolunu ve
//! ROS domain'ini kullanır; yalnız kendi süreçlerini kapatır. ~2,5 dakika sürer, 45 saniyesinde işlemciyi doldurur.
//!
//! `cargo test -p sysblackbox-agent --test ros_kaydi -- --ignored --nocapture`

use ortak::ayar::Ayar;
use ortak::kayit::{birlestir, oku, Katman, Kayit};
use ortak::teshis::ros::{ros_olaylari, EslikTuru};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const ROS_ORTAMI: [(&str, &str); 2] = [("ROS_DOMAIN_ID", "90"), ("ROS_LOCALHOST_ONLY", "1")];
const TOPIC: &str = "/kayit_deneme/lidar/nokta";
const YUK_SURESI: Duration = Duration::from_secs(45);
const EN_COK_SICAKLIK_C: f64 = 95.0;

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

fn yayinci(ad: &str, klasor: &Path) -> Surec {
    let komut = Command::new("/bin/bash")
        .args(["-c", "for s in /opt/ros/*/setup.bash; do . \"$s\"; done; exec python3 \"$0\" \"$@\""])
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ros/tests/helpers/publisher_ros2.py"))
        .args(["ayarli", "/kayit_deneme", ad, &format!("{ad}/nokta"), "20"])
        .envs(ROS_ORTAMI)
        .env("ROS_LOG_DIR", klasor)
        .stdin(Stdio::piped())
        .spawn();
    Surec(komut.unwrap())
}

fn simdi_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as u64
}

fn bekle_sn(sn: u64) {
    std::thread::sleep(Duration::from_secs(sn));
}

/// En sıcak ısı bölgesi.
fn sicaklik_c() -> f64 {
    let bolgeler = std::fs::read_dir("/sys/class/thermal").into_iter().flatten().flatten();
    let oku = |y: PathBuf| std::fs::read_to_string(y.join("temp")).ok()?.trim().parse::<f64>().ok();
    bolgeler.filter_map(|g| oku(g.path())).fold(0.0, f64::max) / 1000.0
}

/// Bütün işlemcileri doldurur; süre dolunca ya da ısınınca bırakır. Gerçek süreyi ve tepe sıcaklığı verir.
fn yukle() -> (Duration, f64) {
    let (dur, bas, mut tepe) = (AtomicBool::new(false), Instant::now(), 0f64);
    std::thread::scope(|s| {
        // İki kat: programların sıra beklediği de görülsün.
        for _ in 0..2 * std::thread::available_parallelism().map_or(1, |n| n.get()) {
            s.spawn(|| while !dur.load(Ordering::Relaxed) { std::hint::spin_loop() });
        }
        while bas.elapsed() < YUK_SURESI && tepe <= EN_COK_SICAKLIK_C {
            std::thread::sleep(Duration::from_millis(100));
            tepe = tepe.max(sicaklik_c());
        }
        dur.store(true, Ordering::Relaxed);
    });
    (bas.elapsed(), tepe)
}

/// Sürecin doğrudan çocukları.
fn cocuklar(pid: u32) -> Vec<u32> {
    let ata = |p: &Path| {
        let stat = std::fs::read_to_string(p.join("stat")).ok()?;
        stat.rsplit(") ").next()?.split(' ').nth(1)?.parse::<u32>().ok()
    };
    std::fs::read_dir("/proc")
        .unwrap()
        .flatten()
        .filter(|g| ata(&g.path()) == Some(pid))
        .filter_map(|g| g.file_name().to_str()?.parse().ok())
        .collect()
}

#[test]
#[ignore = "kurulu ROS 2 ve dbus-daemon gerekir, işlemciyi 45 saniye doldurur"]
fn hiz_dususu_ve_kayip_node_kara_kutuya_girer() {
    let g = Gecici(std::env::temp_dir().join(format!("sysblackbox-ros-{}", std::process::id())));
    std::fs::create_dir_all(g.0.join("sysblackbox")).unwrap();
    let ayar = format!(
        "kara_kutu: {{ros_kaydi: true, ros_topicleri: [{TOPIC}], ros_domain_id: 90, yazma_araligi_sn: 10, program_araligi_sn: 10}}\n"
    );
    std::fs::write(g.0.join("sysblackbox/ayar.yaml"), ayar).unwrap();
    let adres = format!("unix:path={}", g.0.join("yol").display());
    // Hizmet klasörü yok: bu veri yolu hiçbir program başlatamaz.
    let yol_ayari = format!(
        "<busconfig><type>session</type><listen>{adres}</listen><policy context=\"default\">\
         <allow send_destination=\"*\" eavesdrop=\"true\"/><allow eavesdrop=\"true\"/><allow own=\"*\"/>\
         </policy></busconfig>"
    );
    std::fs::write(g.0.join("yol.conf"), yol_ayari).unwrap();
    let yol = Command::new("dbus-daemon")
        .arg("--nofork")
        .arg(format!("--config-file={}", g.0.join("yol.conf").display()))
        .spawn();
    let _yol = Surec(yol.unwrap());

    let mut lidar = yayinci("lidar", &g.0);
    let kamera = yayinci("kamera", &g.0);
    let mut ajan = Surec(
        Command::new(env!("CARGO_BIN_EXE_sysblackbox-agent"))
            .env("DBUS_SESSION_BUS_ADDRESS", &adres)
            .envs(["XDG_RUNTIME_DIR", "XDG_STATE_HOME", "XDG_CONFIG_HOME", "XDG_CACHE_HOME", "ROS_LOG_DIR"].map(|a| (a, &g.0)))
            // Domain yalnız ayardan gelir; ortamdaki yanlış değer ezilmeli.
            .envs([("ROS_DOMAIN_ID", "91"), ROS_ORTAMI[1]])
            .spawn()
            .unwrap(),
    );

    bekle_sn(20);
    let kopru = cocuklar(ajan.0.id());
    assert_eq!(kopru.len(), 1, "köprü çalışmıyor");
    // Fast DDS, öldürülen node'u yaklaşık 20 saniye daha gösterir.
    drop(kamera);
    bekle_sn(50);
    let dusus_ms = simdi_ms();
    writeln!(lidar.0.stdin.as_mut().unwrap(), "5").unwrap();
    let (yuk, tepe_c) = yukle();
    let bitis_ms = simdi_ms();
    println!("yük {yuk:?}, tepe {tepe_c} °C");
    writeln!(lidar.0.stdin.as_mut().unwrap(), "20").unwrap();
    bekle_sn(25);

    // Köprü ölünce kara kutu sürer.
    let olum_ms = simdi_ms();
    Command::new("/usr/bin/kill").args(["-KILL", &kopru[0].to_string()]).status().unwrap();
    bekle_sn(12);
    assert!(ajan.0.try_wait().unwrap().is_none(), "köprüyle birlikte ajan da kapandı");
    let bas = Instant::now();
    Command::new("/usr/bin/kill").args(["-TERM", &ajan.0.id().to_string()]).status().unwrap();
    let yeni_kopru = cocuklar(ajan.0.id());
    assert!(ajan.0.wait().unwrap().success());
    println!("ajan {:?} içinde kapandı", bas.elapsed());
    for pid in yeni_kopru {
        assert!(!Path::new(&format!("/proc/{pid}")).exists(), "köprü kaldı: {pid}");
    }

    let kayitlar = oku(&g.0.join("sysblackbox"), Katman::Ayrinti, 0, u64::MAX);
    for k in &kayitlar {
        let sn = (k.zaman_ms as i64 - dusus_ms as i64) / 1000;
        println!("{sn:>5} sn cpu {:?} b_cpu {:?} kisma {:?} ros {:?}", k.cpu, k.cpu_baski, k.cpu_isi_kisma_ms, k.ros);
    }
    assert!(kayitlar.last().unwrap().zaman_ms > olum_ms + 5000);
    let kaybolan: Vec<&str> =
        kayitlar.iter().filter_map(|k: &Kayit| k.ros.as_ref()).flat_map(|r| &r.kaybolanlar).map(|k| k.ad.as_str()).collect();
    assert_eq!(kaybolan, ["/kayit_deneme/kamera"]);

    let ros = birlestir(&kayitlar).unwrap().ros.unwrap();
    assert_eq!((ros.domain, ros.dugum_sayisi), (Some(90), Some(2)));

    let olaylar = ros_olaylari(&kayitlar, &Ayar::metinden("").teshis);
    println!("{olaylar:#?}");
    assert_eq!(olaylar.len(), 1);
    let (d, eslik) = (&olaylar[0].dusus, &olaylar[0].eslik_edenler);
    assert!(d.topic == TOPIC && !d.suruyor);
    assert!((d.beklenen_hz - 20.0).abs() < 1.5 && (d.en_dusuk_hz - 5.0).abs() < 1.5, "{d:?}");
    assert!(d.baslangic_ms.abs_diff(dusus_ms) < 15_000 && d.bitis_ms.abs_diff(bitis_ms) < 15_000, "{d:?}");
    // Isınma yükü erken kestiyse işlemci yeterince uzun dolu kalmamış olabilir.
    if yuk >= Duration::from_secs(20) {
        assert!(eslik.iter().any(|e| e.tur == EslikTuru::CpuDoygunlugu && !e.onceden_de_vardi), "{eslik:?}");
    }

    // Mesajın içi ve komut satırı diske girmez.
    for dosya in std::fs::read_dir(g.0.join("sysblackbox")).unwrap().flatten() {
        let icerik = String::from_utf8_lossy(&std::fs::read(dosya.path()).unwrap_or_default()).into_owned();
        for yasak in ["mesajin_icerigi", "publisher_ros2.py", "PointStamped"] {
            assert!(!icerik.contains(yasak), "{yasak}: {:?}", dosya.path());
        }
    }
}
