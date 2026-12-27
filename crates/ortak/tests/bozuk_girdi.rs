//! Bozuk ayar, kayıt, /proc ve .desktop metinleri paniğe yol açmamalı.

mod rastgele;

use ortak::ayar::Ayar;
use ortak::baslangic_kaydi::{duzenle, AjanKomutu};
use ortak::islem::proc::*;
use ortak::islem::uygulama::UygulamaDizini;
use ortak::kayit::*;
use ortak::metin::Dil;
use ortak::olcum::AjanSatiri;
use ortak::teshis::{olcumlerden, ros::*, teshis};
use rastgele::{dene, dene_agir};
use std::path::{Path, PathBuf};

const VARSAYILAN: &str = include_str!("../../../config/varsayilan.yaml");
const KAYIT: &str = r#"{"z":1800000000000,"s":10000,"cpu":[40,90.5],"cpu_c":[60,70],"kisma":300,"ram":[8,9],"ram_t":16,"takas_g":[1,2],"disk_o":[5,6],"disk_m":[99,100],"b_cpu":[1,2],"b_ram":[30,40],"b_disk":[50,60],"gpu":[{"ad":"G","k":[99,100],"c":[80,81],"w":[50,51],"w_s":[50,50],"kis_c":[100,100]}],"prog":[{"ad":"a","cpu":[50,60],"ram":[1,1],"bek":[5,6]}],"prog_s":30000,"ros":{"t":[{"ad":"/scan","hz":[10,9.5],"yas":[4,5]}],"kayip":[{"ad":"/n","z":5}],"kayip_f":1,"d":0,"n":3}}"#;
const OLCUM: &str = r#"{"zaman_ms":1800000000000,"cpu":{"model":"x","kullanim_yuzde":95.0,"sicaklik_c":90.0,"guc_w":null,"yuk_ortalamasi":[1,2,3],"acik_kalma_sn":5,"cekirdekler":[{"no":0,"fiziksel_no":0,"kullanim_yuzde":9.0,"frekans_mhz":800,"sicaklik_c":50.0}]},"bellek":{"toplam":100,"kullanilan":99,"kullanilabilir":1,"onbellek":1,"takas_toplam":9,"takas_kullanilan":8},"diskler":[],"gpular":[],"zorlanma":{"cpu_isi_kisma_ms":500},"ag":[],"fanlar":[]}"#;

struct Gecici(PathBuf);

impl Gecici {
    fn yeni(ad: &str) -> Self {
        let yol = std::env::temp_dir().join(format!("sysblackbox-bozuk-{ad}-{}", std::process::id()));
        std::fs::create_dir(&yol).unwrap();
        Gecici(yol)
    }
}

impl Drop for Gecici {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn bozuk_ayar() {
    dene_agir("ayar", 1, |r| {
        let a = Ayar::metinden(&r.boz_metin(&[VARSAYILAN, "ajan: {yenileme_ms: 500}\nkara_kutu: &a {x: *a}\n"]));
        assert!((250..=10_000).contains(&a.yenileme_ms) && a.kara_kutu.ros_topicleri.len() <= 8);
        assert!((4..=1024).contains(&a.kara_kutu.en_cok_mb) && a.cpu_bicimi.chars().count() <= 80);
    });
    // Üstel açılan takma adlar ve aşırı iç içelik sınırda durmalı.
    let mut bomba = String::from("a0: &a0 [x,x,x,x,x,x,x,x,x]\n");
    for i in 1..30 {
        let o = format!("*a{}", i - 1);
        bomba += &format!("a{i}: &a{i} [{}]\n", [o.as_str(); 9].join(","));
    }
    let bas = std::time::Instant::now();
    assert_eq!(Ayar::metinden(&bomba), Ayar::metinden(""));
    assert_eq!(Ayar::metinden(&"[".repeat(60_000)), Ayar::metinden(""));
    assert!(bas.elapsed().as_secs() < 10, "{:?}", bas.elapsed());
}

#[test]
fn bozuk_kayit() {
    let g = Gecici::yeni("kayit");
    let a = Ayar::metinden("");
    dene("kayıt", 2, |r| {
        let icerik: Vec<u8> = (0..4).flat_map(|_| [r.boz(&[KAYIT]), b"\n".to_vec()].concat()).collect();
        std::fs::write(g.0.join(dosya_adi(Katman::Ayrinti, 1)), icerik).unwrap();
        let k = oku(&g.0, Katman::Ayrinti, 0, u64::MAX);
        let _ = (birlestir(&k), teshis(&k, &a.teshis), ros_olaylari(&k, &a.teshis), hiz_dususleri(&k, &a.teshis));
        let _ = karsilastir(&k[..k.len() / 2], &k[k.len() / 2..]);
        k.iter().for_each(|k| assert!(k.baslangic_ms() <= k.zaman_ms));
    });
}

#[test]
fn bozuk_soket_satiri() {
    let a = Ayar::metinden("");
    dene("soket satırı", 3, |r| {
        let s: Vec<AjanSatiri> = (0..3).filter_map(|_| serde_json::from_slice(&r.boz(&[OLCUM])).ok()).collect();
        let o: Vec<_> = s.iter().map(|s| s.ajan.clone()).collect();
        let _ = olcumlerden(&o, &[], &a.teshis);
        s.iter().for_each(|s| drop((Kayit::satirdan(s, 1000), s.ag_toplami())));
    });
}

#[test]
fn bozuk_proc() {
    const STAT: &str = "43 (a (b) ) R 1) S 1 1 1 0 -1 4 1 0 0 0 250 150 0 0 20 0 4 0 9876 1000 512 1844\n";
    const CGROUP: &str = "0::/user.slice/app.slice/app-gnome-gnome\\x2dsystem-42.scope\n";
    const SNAP: &str = "0::/user.slice/snap.code.code-1234abcd-5678-90ef-1234-567890abcdef.scope\n";
    dene("proc", 4, |r| {
        let m = r.boz_metin(&[STAT, CGROUP, SNAP, "Uid:\t1000\t1\n", "read_bytes: 5\nwrite_bytes: 6\n"]);
        let _ = (stat_ayristir(&m), status_uid_ayristir(&m), io_ayristir(&m), cgroup_uygulama_bilgisi(&m));
    });
}

#[test]
fn bozuk_desktop() {
    let g = Gecici::yeni("desktop");
    dene("desktop", 5, |r| {
        let m = r.boz(&["[Desktop Entry]\nName=A\nName[tr]=B\nIcon=c\nExec=\"/usr/bin/a b\" %U\nStartupWMClass=X\n"]);
        std::fs::write(g.0.join("a.desktop"), m).unwrap();
        let _ = UygulamaDizini::klasorlerden_tara(std::slice::from_ref(&g.0), Dil::Tr).eslestir(Some("org.a"));
    });
}

#[test]
fn bozuk_baslangic_kaydi() {
    let ajan = AjanKomutu::yeni(Path::new("/usr/bin/sysblackbox-agent")).unwrap();
    let ornek = "[Desktop Entry]\r\nName=a\nExec=\"/eski yol/sysblackbox-agent\" --gecikmeli\nHidden=true\n[X]\nExec=b\n";
    dene("autostart", 10, |r| {
        let m = r.boz(&[ornek]);
        for acik in [true, false] {
            assert!(duzenle(&m, acik).len() <= m.len() + 128);
            assert!(ajan.duzenle(&m, acik, |_| false).len() <= m.len() + 512);
        }
    });
}

/// Adı `.desktop` ile biten boru okuyan iş parçacığını sonsuza dek bekletmemeli.
#[test]
fn desktop_borusu_bekletmez() {
    let g = Gecici::yeni("boru");
    let boru = g.0.join("a.desktop");
    assert!(std::process::Command::new("mkfifo").arg(&boru).status().unwrap().success());
    let (yolla, al) = std::sync::mpsc::channel();
    let k = g.0.clone();
    std::thread::spawn(move || {
        UygulamaDizini::klasorlerden_tara(&[k], Dil::Tr);
        let _ = yolla.send(());
    });
    assert!(al.recv_timeout(std::time::Duration::from_secs(3)).is_ok(), "tarama boruda takıldı");
}
