//! Uzun süren sorunda bir kez masaüstü bildirimi (isteğe bağlı, varsayılan kapalı).
//!
//! Kararı `ortak::teshis` kuralları verir; yalnız bakılan süre uzundur. D-Bus işi kendi iş
//! parçacığındadır; masaüstü yanıt vermezse ölçüm döngüsü beklemez.

use ortak::ayar::{self, Ayar, BildirimAyari, TeshisAyari};
use ortak::kayit::Kayit;
use ortak::metin::{doldur, metin, Metin};
use ortak::teshis::{teshis, Onem, Sonuc, Tur};
use std::collections::HashMap;
use std::io;
use std::sync::mpsc::{sync_channel, SyncSender};
use std::time::Duration;
use zbus::blocking::{connection, Connection};
use zbus::zvariant::Value;

/// Kurulu paketin simgesi; yoksa masaüstü simgesiz gösterir.
const SIMGE: &str = "sysblackbox";
/// Masaüstü bu sürede yanıt vermezse vazgeçilir.
const YANIT_SURESI: Duration = Duration::from_secs(10);

pub struct Bildirimci {
    izleyici: Izleyici,
    metin: &'static Metin,
    kanal: SyncSender<String>,
}

impl Bildirimci {
    /// Ayardan kapalıysa `None`; o zaman iş parçacığı da açılmaz.
    pub fn ac(ayar: &Ayar, kara_kutu_acik: bool) -> io::Result<Option<Self>> {
        if !ayar.bildirim.acik {
            return Ok(None);
        }
        if !kara_kutu_acik {
            eprintln!("kara kutu kapalı: bildirimler çalışmaz");
            return Ok(None);
        }
        // Dil değişirse ajanın yeniden başlaması gerekir.
        let metin = metin(ayar::dil_secimi().coz());
        let (kanal, al) = sync_channel::<String>(1);
        std::thread::Builder::new().name("bildirim".into()).spawn(move || {
            for govde in al {
                // Bağlantı her seferinde açılır: bildirim seyrektir, arada D-Bus yeniden başlamış olabilir.
                let baglanti = connection::Builder::session().and_then(|b| b.method_timeout(YANIT_SURESI).build());
                if let Err(h) = baglanti.and_then(|b| yolla(&b, metin, &govde)) {
                    eprintln!("bildirim gösterilemedi: {h}");
                }
            }
        })?;
        Ok(Some(Bildirimci { izleyici: Izleyici::yeni(&ayar.bildirim, &ayar.teshis), metin, kanal }))
    }

    /// Kara kutunun tamamlanan her ayrıntılı kaydı buraya gelir.
    pub fn ekle(&mut self, k: Kayit, gecen: Duration) {
        let yeniler = self.izleyici.ekle(k, gecen);
        if !yeniler.is_empty() {
            // Önceki bildirim hâlâ gösterilemediyse masaüstü yanıt vermiyordur; yenisi yığılmaz.
            let _ = self.kanal.try_send(govde(self.metin, &yeniler));
        }
    }
}

/// Bir sorunun türü ve ekran kartıysa kartın sırası.
type Anahtar = (Tur, Option<usize>);

struct Izleyici {
    teshis: TeshisAyari,
    sessizlik: Duration,
    /// Son `pencere_sn` kadar süreyi kapsayan kayıtlar.
    kayitlar: Vec<Kayit>,
    /// Haber verilen sorunlar.
    verilen: HashMap<Anahtar, Verilen>,
}

struct Verilen {
    an: Duration,
    /// Sorun o zamandan beri hiç kesilmedi.
    suruyor: bool,
}

impl Izleyici {
    fn yeni(b: &BildirimAyari, t: &TeshisAyari) -> Self {
        Izleyici {
            teshis: TeshisAyari { pencere_sn: b.pencere_sn, en_az_sn: b.en_az_sn, ..t.clone() },
            sessizlik: Duration::from_secs(b.sessizlik_dk * 60),
            kayitlar: Vec::new(),
            verilen: HashMap::new(),
        }
    }

    /// Şimdi haber verilecek sorunlar. Süren sorun yinelenmez; bitip yeniden başlayan sorun
    /// sessizlik süresi dolunca söylenir.
    fn ekle(&mut self, k: Kayit, gecen: Duration) -> Vec<Sonuc> {
        self.kayitlar.push(k);
        son_sureyi_tut(&mut self.kayitlar, self.teshis.pencere_sn);
        let mut sonuclar = teshis(&self.kayitlar, &self.teshis);
        // Bilgi arıza değildir: ör. oyun oynarken kartın dolu olması beklenir.
        sonuclar.retain(|s| s.onem > Onem::Bilgi);
        for (anahtar, v) in &mut self.verilen {
            v.suruyor &= sonuclar.iter().any(|s| (s.tur, s.gpu) == *anahtar);
        }
        sonuclar.retain(|s| {
            let yeni = self
                .verilen
                .get(&(s.tur, s.gpu))
                .is_none_or(|v| !v.suruyor && gecen.saturating_sub(v.an) >= self.sessizlik);
            if yeni {
                self.verilen.insert((s.tur, s.gpu), Verilen { an: gecen, suruyor: true });
            }
            yeni
        });
        sonuclar
    }
}

/// Sondan geriye `pencere_sn` kadar süreyi kapsayan kayıtlar kalır.
pub fn son_sureyi_tut(kayitlar: &mut Vec<Kayit>, pencere_sn: u64) {
    let mut sure = 0;
    let kalan = kayitlar.iter().rev().take_while(|k| {
        let gerekli = sure < pencere_sn * 1000;
        sure += k.sure_ms;
        gerekli
    });
    let fazla = kayitlar.len() - kalan.count();
    kayitlar.drain(..fazla);
}

/// Her sorun bir satır, en önemlisi başta.
fn govde(m: &Metin, sorunlar: &[Sonuc]) -> String {
    sorunlar.iter().map(|s| cumle(m, s)).collect::<Vec<_>>().join("\n")
}

pub fn cumle(m: &Metin, s: &Sonuc) -> String {
    match (s.tur, &s.program) {
        (Tur::BellekBaskisi, _) => m.teshis_tur_bellek_baskisi.into(),
        (Tur::CpuIsinma, _) => m.teshis_tur_cpu_isinma.into(),
        (Tur::GpuIsinma, _) => m.teshis_tur_gpu_isinma.into(),
        (Tur::DiskBekleme, _) => m.teshis_tur_disk_bekleme.into(),
        (Tur::CpuDoygun, Some(p)) => doldur(m.teshis_tur_cpu_doygun_program, &[("program", &duz_metin(p))]),
        (Tur::CpuDoygun, None) => m.teshis_tur_cpu_doygun.into(),
        (Tur::GpuGucSiniri, _) => m.teshis_tur_gpu_guc_siniri.into(),
        (Tur::GpuSiniri, _) => m.teshis_tur_gpu_siniri.into(),
    }
}

/// Masaüstü gövdeyi biçimlendirme olarak yorumlayabilir; program adı güvenilmez metindir.
fn duz_metin(ad: &str) -> String {
    ad.replace(['<', '>', '&'], "_")
}

fn yolla(baglanti: &Connection, m: &Metin, govde: &str) -> zbus::Result<()> {
    const AD: &str = "org.freedesktop.Notifications";
    // Eylem yok; süre masaüstünün varsayılanıdır (-1).
    let ipuclari: HashMap<&str, Value> = HashMap::from([("urgency", Value::U8(1))]);
    let icerik = (m.uygulama_adi, 0u32, SIMGE, m.ajan_bildirim_baslik, govde, [""; 0].as_slice(), ipuclari, -1i32);
    baglanti.call_method(Some(AD), "/org/freedesktop/Notifications", Some(AD), "Notify", &icerik)?;
    Ok(())
}

#[cfg(test)]
mod testler {
    use super::*;
    use ortak::kayit::{Deger, GpuKaydi, Program};
    use ortak::metin::{EN, TR};

    /// 10 saniyelik kayıtları sırayla veren deneme düzeneği. Varsayılan ayar: 180 saniyede 120, 60 dakika.
    struct Deneme {
        izleyici: Izleyici,
        gecen: u64,
    }

    impl Deneme {
        fn yeni() -> Self {
            let a = Ayar::metinden("");
            Deneme { izleyici: Izleyici::yeni(&a.bildirim, &a.teshis), gecen: 0 }
        }

        /// Haber verilen anlar (saniye) ve türler.
        fn ilerle(&mut self, sn: u64, f: impl Fn(&mut Kayit)) -> Vec<(u64, Tur)> {
            let mut haberler = Vec::new();
            for _ in 0..sn / 10 {
                self.gecen += 10;
                let mut k =
                    Kayit { zaman_ms: (1_000_000 + self.gecen) * 1000, sure_ms: 10_000, ..Default::default() };
                f(&mut k);
                let yeni = self.izleyici.ekle(k, Duration::from_secs(self.gecen));
                haberler.extend(yeni.into_iter().map(|s| (self.gecen, s.tur)));
            }
            haberler
        }
    }

    fn disk(k: &mut Kayit) {
        k.disk_baski = Some(Deger::tek(50.0));
    }

    fn dolu_islemci(k: &mut Kayit) {
        k.cpu = Some(Deger::tek(100.0));
    }

    #[test]
    fn uzun_suren_sorun_bir_kez_soylenir() {
        let mut d = Deneme::yeni();
        assert!(d.ilerle(110, disk).is_empty());
        assert_eq!(d.ilerle(10, disk), [(120, Tur::DiskBekleme)]);
        // Saatlerce sürse de yinelenmez.
        assert!(d.ilerle(3 * 3600, disk).is_empty());
        assert!(d.izleyici.kayitlar.len() <= 18);
    }

    #[test]
    fn kisa_sorun_ve_bilgi_haber_degil() {
        let mut d = Deneme::yeni();
        for _ in 0..20 {
            assert!(d.ilerle(60, disk).is_empty());
            assert!(d.ilerle(120, |_| {}).is_empty());
        }
        let dolu_kart = |k: &mut Kayit| {
            k.gpular = vec![GpuKaydi { ad: "G".into(), kullanim: Some(Deger::tek(100.0)), ..Default::default() }];
        };
        assert!(d.ilerle(3600, dolu_kart).is_empty());
    }

    #[test]
    fn yinelenen_sorun_sessizlikten_sonra_soylenir() {
        let mut d = Deneme::yeni();
        assert_eq!(d.ilerle(120, disk).len(), 1);
        d.ilerle(600, |_| {});
        // Sessizlik içinde başlayan sorun, süre dolduğunda (120 + 3600) hâlâ sürüyorsa söylenir.
        assert_eq!(d.ilerle(3600, disk), [(3720, Tur::DiskBekleme)]);
        d.ilerle(4000, |_| {});
        assert_eq!(d.ilerle(200, disk).len(), 1);
    }

    #[test]
    fn baska_sorun_sessizligi_beklemez() {
        let mut d = Deneme::yeni();
        assert_eq!(d.ilerle(120, disk).len(), 1);
        let ikisi = |k: &mut Kayit| {
            disk(k);
            dolu_islemci(k);
        };
        assert_eq!(d.ilerle(300, ikisi), [(240, Tur::CpuDoygun)]);
    }

    #[test]
    fn govde_iki_dilde_ve_bicimlendirmesiz() {
        let mut izleyici = Deneme::yeni().izleyici;
        izleyici.teshis.en_az_sn = 10;
        let mut k = Kayit { zaman_ms: 10_000, sure_ms: 10_000, ..Default::default() };
        dolu_islemci(&mut k);
        disk(&mut k);
        k.program_sure_ms = 10_000;
        k.programlar =
            vec![Program { ad: "<b>a&{kart}".into(), cpu: Deger::tek(90.0), ..Default::default() }];
        let s = izleyici.ekle(k, Duration::from_secs(10));
        let tr = govde(&TR, &s);
        assert_eq!(tr.lines().count(), 2);
        assert!(tr.contains("_b_a_{kart} tarafından") && !tr.contains(['<', '&']), "{tr}");
        assert!(govde(&EN, &s).starts_with("Programs are waiting on disk"));
    }

    /// Bildirim sunucusunun yerine geçer; geleni kanala verir.
    struct SahteMasaustu(std::sync::mpsc::Sender<(String, String, String)>);

    #[zbus::interface(name = "org.freedesktop.Notifications")]
    impl SahteMasaustu {
        #[allow(clippy::too_many_arguments)]
        fn notify(
            &self,
            uygulama: String,
            _yerine: u32,
            _simge: String,
            baslik: String,
            govde: String,
            eylemler: Vec<String>,
            ipuclari: HashMap<String, zbus::zvariant::OwnedValue>,
            sure: i32,
        ) -> u32 {
            assert!(eylemler.is_empty() && ipuclari.contains_key("urgency") && sure == -1);
            self.0.send((uygulama, baslik, govde)).unwrap();
            1
        }
    }

    /// Düşünce süreci kapatır; deneme yarıda kalsa da veri yolu açık kalmaz.
    struct Surec(std::process::Child);

    impl Drop for Surec {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    /// Kendi veri yolunu kurar; kullanıcının ekranına bildirim gitmez.
    #[test]
    fn ozel_veri_yolunda_gosterilir() {
        use std::io::{BufRead, BufReader};
        use std::process::{Command, Stdio};
        let g = crate::gecici::GeciciKlasor::yeni();
        let ayar = g.yol().join("yol.conf");
        let icerik = format!(
            "<busconfig><type>session</type><listen>unix:path={}</listen><policy context=\"default\">\
             <allow send_destination=\"*\"/><allow eavesdrop=\"true\"/><allow own=\"*\"/></policy></busconfig>",
            g.yol().join("yol").display()
        );
        std::fs::write(&ayar, icerik).unwrap();
        let komut = Command::new("dbus-daemon")
            .args(["--nofork", "--print-address"])
            .arg(format!("--config-file={}", ayar.display()))
            .stdout(Stdio::piped())
            .spawn();
        let Ok(mut yol) = komut.map(Surec) else {
            eprintln!("dbus-daemon yok, deneme atlandı");
            return;
        };
        let mut adres = String::new();
        BufReader::new(yol.0.stdout.take().unwrap()).read_line(&mut adres).unwrap();
        let kur = || connection::Builder::address(adres.trim()).unwrap().method_timeout(YANIT_SURESI);

        let baglanti = kur().build().unwrap();
        // Bildirim sunucusu yoksa hata döner, beklenmez.
        assert!(yolla(&baglanti, &TR, "x").is_err());
        let (kanal, al) = std::sync::mpsc::channel();
        let _masaustu = kur()
            .name("org.freedesktop.Notifications")
            .unwrap()
            .serve_at("/org/freedesktop/Notifications", SahteMasaustu(kanal))
            .unwrap()
            .build()
            .unwrap();
        yolla(&baglanti, &TR, "satır").unwrap();
        let beklenen = (TR.uygulama_adi.into(), TR.ajan_bildirim_baslik.into(), "satır".into());
        assert_eq!(al.recv_timeout(Duration::from_secs(5)).unwrap(), beklenen);
    }

    #[test]
    fn kapaliyken_ve_kara_kutusuz_acilmaz() {
        assert!(Bildirimci::ac(&Ayar::metinden(""), true).unwrap().is_none());
        assert!(Bildirimci::ac(&Ayar::metinden("bildirim: {acik: true}"), false).unwrap().is_none());
    }
}
