//! İstemci, kendi yazdığımız sahte köprüye karşı. ROS gerekmez.

use robotik::sozlesme::RedNedeni;
use robotik::{Ayar, Durum, Goruntu, HataNedeni, IzlemeHatasi, Kopru};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Deneme {
    kopru: Option<Kopru>,
    kayit: PathBuf,
}

impl Deneme {
    fn yeni(kip: &str, degistir: impl FnOnce(&mut Ayar)) -> Self {
        let kayit = std::env::temp_dir().join(format!("robotik-{}-{kip}", std::process::id()));
        let _ = std::fs::remove_file(&kayit);
        let mut a = Ayar {
            kopru_yolu: Some(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ros/tests/helpers/fake_bridge.py")),
            ortam: vec![("SAHTE".into(), kip.into()), ("SAHTE_KAYIT".into(), kayit.to_str().unwrap().into())],
            ilk_deneme_ms: 50,
            en_cok_deneme: 2,
            kapanma_bekleme_ms: 1000,
            sonlandirma_bekleme_ms: 200,
            ..Ayar::default()
        };
        degistir(&mut a);
        let kopru = Kopru::yeni(a);
        kopru.baslat();
        Deneme { kopru: Some(kopru), kayit }
    }

    fn kopru(&self) -> &Kopru {
        self.kopru.as_ref().unwrap()
    }

    fn bekle(&self, kosul: impl Fn(&Goruntu) -> bool) -> Arc<Goruntu> {
        let son = Instant::now() + Duration::from_secs(15);
        loop {
            let g = self.kopru().goruntu();
            if kosul(&g) {
                return g;
            }
            assert!(Instant::now() < son, "beklenen durum gelmedi: {g:?}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn kayit(&self) -> Vec<String> {
        std::fs::read_to_string(&self.kayit).unwrap_or_default().lines().map(str::to_owned).collect()
    }

    fn pidler(&self) -> Vec<String> {
        self.kayit().iter().filter_map(|s| Some(s.strip_prefix("pid ")?.to_owned())).collect()
    }

    /// Köprüyü bırakır, bütün süreçlerin gittiğini denetler (zombi de kalmamalı), kapanma süresini döner.
    fn birak(mut self) -> Duration {
        let bas = Instant::now();
        drop(self.kopru.take());
        let sure = bas.elapsed();
        for p in self.pidler() {
            assert!(!surec_var(&p), "süreç kaldı: {p}");
        }
        sure
    }
}

impl Drop for Deneme {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.kayit);
    }
}

/// PID bu arada başkasına geçmiş olabilir; yalnız kendi betiğimiz ya da kendi zombimiz sayılır.
fn surec_var(pid: &str) -> bool {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
    stat.contains("(fake_bridge") || stat.contains(") Z ")
}

fn calisiyor(g: &Goruntu) -> bool {
    g.durum == Durum::Calisiyor
}

#[test]
fn olagan_akis() {
    let d = Deneme::yeni("olagan", |_| {});
    let g = d.bekle(|g| calisiyor(g) && g.dugumler.len() == 2 && g.yuk.is_some());
    assert_eq!(g.dugumler[1].tam_ad(), "/r/b");
    assert_eq!(d.kopru().izle("bozuk ad"), Err(IzlemeHatasi::GecersizTopic));
    d.kopru().izle("/a").unwrap();
    d.kopru().izle("/b").unwrap();
    d.bekle(|g| g.izlenenler.len() == 2 && g.izlenenler.iter().all(|i| i.olcum.is_some()));
    d.kopru().birak("/a");
    d.bekle(|g| g.izlenenler.len() == 1 && d.kayit().contains(&"birak /a".into()));

    // Sayfa gizlenip açılınca süreç değişir, izlenen topic yeniden bildirilir, geçmişi durur.
    d.kopru().durdur();
    let g = d.bekle(|g| g.durum == Durum::Kapali);
    assert!(g.yuk.is_none() && g.izlenenler[0].olcum.is_none());
    assert!(!surec_var(&d.pidler()[0]));
    d.kopru().baslat();
    d.bekle(|g| calisiyor(g) && g.izlenenler[0].gecmis.noktalar().len() == 2);
    assert_eq!(d.pidler().len(), 2);
    assert!(d.birak() < Duration::from_millis(900));
}

#[test]
fn izleme_siniri() {
    let k = Kopru::yeni(Ayar::default());
    for i in 0..8 {
        k.izle(&format!("/t{i}")).unwrap();
    }
    assert_eq!(k.izle("/fazla"), Err(IzlemeHatasi::SinirDolu));
    assert_eq!(k.izle("/t0"), Ok(()));
}

#[test]
fn kopunca_sinirli_yeniden_dener() {
    let d = Deneme::yeni("kopan", |_| {});
    d.bekle(calisiyor);
    d.kopru().izle("/a").unwrap();
    let vazgecti = |g: &Goruntu| matches!(g.durum, Durum::Hata { sonraki_deneme_ms: None, .. });
    let g = d.bekle(vazgecti);
    assert_eq!(g.durum, Durum::Hata { neden: HataNedeni::Kapandi { kod: Some(7) }, sonraki_deneme_ms: None });
    // İlk çalışma ve iki deneme; her birinde topic yeniden bildirildi.
    assert_eq!(d.pidler().len(), 3);
    assert_eq!(d.kayit().iter().filter(|s| *s == "izle /a").count(), 3);
    assert!(d.kopru().hata_ciktisi().contains("koptu"));
    // Kullanıcı isterse baştan dener.
    d.kopru().baslat();
    d.bekle(|g| d.pidler().len() == 6 && vazgecti(g));
    d.birak();
}

#[test]
fn bozuk_ve_dev_satir_atlanir() {
    for (kip, atilan) in [("bozuk", 3), ("dev_satir", 1)] {
        let d = Deneme::yeni(kip, |_| {});
        let g = d.bekle(|g| g.yuk.is_some() && g.dugumler.len() == 2);
        assert_eq!((g.atilan_satir, &g.durum), (atilan, &Durum::Calisiyor), "{kip}");
        d.birak();
    }
}

#[test]
fn donan_ve_hic_konusmayan_kopru_kapatilir() {
    for kip in ["donan", "sessiz"] {
        let d = Deneme::yeni(kip, |a| {
            (a.donma_siniri_ms, a.en_cok_deneme) = (300, 1);
            // Yavaş makinede olağan başlangıç takılma sanılmasın.
            a.baslatma_siniri_ms = if kip == "sessiz" { 500 } else { 10_000 };
        });
        d.bekle(|g| g.durum == Durum::Hata { neden: HataNedeni::Dondu, sonraki_deneme_ms: None });
        d.birak();
    }
}

#[test]
fn surum_uyusmazligi_ayri_durum() {
    let d = Deneme::yeni("yeni_surum", |_| {});
    d.bekle(|g| g.durum == Durum::SurumUyusmuyor { gelen: 2 });
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(d.pidler().len(), 1, "yeniden denenmemeli");
    assert!(!surec_var(&d.pidler()[0]));
    d.birak();
}

#[test]
fn ros_durumlari() {
    let d = Deneme::yeni("ros_yok", |_| {});
    d.bekle(|g| g.durum == Durum::RosYok);
    assert_eq!(d.pidler().len(), 1);
    d.birak();

    let d = Deneme::yeni("ros_baslamadi", |_| {});
    d.bekle(|g| g.durum == Durum::Hata { neden: HataNedeni::RosBaslamadi, sonraki_deneme_ms: None });
    d.birak();

    let d = Deneme::yeni("roscore", |_| {});
    d.bekle(|g| g.durum == Durum::RoscoreYok);
    d.bekle(calisiyor);
    d.birak();

    let d = Deneme::yeni("yok", |a| a.kopru_yolu = Some("/yok/start.sh".into()));
    d.bekle(|g| g.durum == Durum::Hata { neden: HataNedeni::Baslatilamadi, sonraki_deneme_ms: None });
    d.birak();
}

#[test]
fn reddedilen_topic_yer_acilinca_izlenir() {
    let d = Deneme::yeni("tek_yer", |_| {});
    d.kopru().izle("/a").unwrap();
    d.bekle(|g| g.izlenenler.iter().any(|i| i.olcum.is_some()));
    d.kopru().izle("/b").unwrap();
    d.bekle(|g| g.izlenenler.iter().any(|i| i.red == Some(RedNedeni::SinirDolu)));
    d.kopru().birak("/a");
    d.bekle(|g| g.izlenenler.len() == 1 && g.izlenenler[0].red.is_none() && g.izlenenler[0].olcum.is_some());
    d.birak();
}

#[test]
fn inatci_surec_zorla_kapatilir() {
    let d = Deneme::yeni("inatci", |a| a.kapanma_bekleme_ms = 200);
    d.bekle(calisiyor);
    let sure = d.birak();
    assert!(sure >= Duration::from_millis(380) && sure < Duration::from_secs(3), "{sure:?}");
}

/// Durmadan yazan köprü ne isteği ne kapanışı geciktirir.
#[test]
fn satir_yagmurunda_istekler_islenir() {
    let d = Deneme::yeni("yagmur", |_| {});
    d.bekle(calisiyor);
    d.kopru().izle("/a").unwrap();
    d.bekle(|g| g.izlenenler.iter().any(|i| i.olcum.is_some()));
    assert!(d.birak() < Duration::from_millis(900));
}

#[test]
fn demo_dolu_baslar() {
    let k = Kopru::demo(Ayar::default());
    assert_eq!(k.goruntu().durum, Durum::Kapali);
    k.baslat();
    let d = Deneme { kopru: Some(k), kayit: PathBuf::new() };
    let g = d.bekle(|g| calisiyor(g) && g.izlenenler.iter().all(|i| i.olcum.is_some()));
    assert_eq!((g.izlenenler.len(), g.dugumler.len(), g.topicler.len(), g.kaybolanlar.len()), (3, 7, 7, 1));
    let tarama = &g.izlenenler[2];
    assert!(tarama.gecmis.noktalar().len() > 100 && tarama.dususler.len() == 1);
    d.kopru().izle("/tf").unwrap();
    d.bekle(|g| g.izlenenler.len() == 4 && g.izlenenler[3].gecmis.noktalar().len() > 100);
}

/// Süreç kapatılırken gelen istek kaybolmamalı: yoksa `drop` hiç bitmez, `baslat` köprüyü açmaz.
#[test]
fn kapanirken_gelen_istek_kaybolmaz() {
    for bekleme in [0, 5, 20] {
        let d = Deneme::yeni("kapanirken", |_| {});
        d.bekle(calisiyor);
        d.kopru().durdur();
        std::thread::sleep(Duration::from_millis(bekleme));
        d.kopru().baslat();
        // Araya sıkışan iki istekte süreç hiç kapanmamış da olabilir; önemli olan çalışır halde kalması.
        std::thread::sleep(Duration::from_millis(400));
        d.bekle(calisiyor);
        d.kopru().durdur();
        std::thread::sleep(Duration::from_millis(bekleme));
        assert!(d.birak() < Duration::from_secs(5));
    }
}
