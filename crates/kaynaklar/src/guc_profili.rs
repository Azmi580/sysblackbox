//! Oyun modu için güç profili: power-profiles-daemon.
//!
//! Kalıcı profil (`ActiveProfile`) hiç yazılmaz; `HoldProfile` ile geçici tutulur. Tutma, onu açan D-Bus
//! bağlantısına bağlıdır: program çökse bile servis tutmayı kendisi kaldırır.
//!
//! DİKKAT: 0.10.1 sürümünde (Ubuntu 22.04) son tutma kalkınca servis, açılışta dosyadan yüklediği profile
//! değil "balanced"a döndü (2026-12-27, tek deneme). Bu yüzden zaten etkin olan profil tutulmaz.

use crate::dbus::{al, baglan, ozellikler, Adres, DbusHatasi, Ozellikler};
use ortak::kayit::temiz_ad;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use zbus::blocking::{Connection, MessageIterator};
use zbus::{message, MatchRule};

const ADRES: Adres<'static> =
    Adres { servis: "net.hadess.PowerProfiles", yol: "/net/hadess/PowerProfiles", arayuz: "net.hadess.PowerProfiles" };
const EN_UZUN_AD: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Profil {
    Tasarruf,
    Dengeli,
    Performans,
    /// Tanınmayan profilin ham adı.
    Diger(String),
}

impl Profil {
    fn coz(ad: &str) -> Self {
        match ad {
            "power-saver" => Profil::Tasarruf,
            "balanced" => Profil::Dengeli,
            "performance" => Profil::Performans,
            diger => Profil::Diger(temiz_ad(diger, EN_UZUN_AD)),
        }
    }
}

/// Servis yalnız bu iki profilin geçici tutulmasına izin verir.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TutulanProfil {
    Tasarruf,
    Performans,
}

impl TutulanProfil {
    fn profil(self) -> Profil {
        Profil::coz(self.ad())
    }

    fn ad(self) -> &'static str {
        match self {
            TutulanProfil::Tasarruf => "power-saver",
            TutulanProfil::Performans => "performance",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfilDurumu {
    pub etkin: Profil,
    /// Bu makinede seçilebilenler.
    pub profiller: Vec<Profil>,
    /// Performansı düşüren nedenin ham adı, ör. `lap-detected`.
    pub kisitlama: Option<String>,
    /// Bütün programların şu an tuttuğu profiller.
    pub tutmalar: Vec<TutmaBilgisi>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TutmaBilgisi {
    pub profil: Profil,
    pub uygulama_kimligi: String,
}

/// Servis kurulu değilse `DbusHatasi::ServisYok`; düğme gizlenir.
pub fn durum_oku() -> Result<ProfilDurumu, DbusHatasi> {
    durum_ayristir(&ozellikler(&baglan()?, ADRES)?).ok_or(DbusHatasi::Yok)
}

fn durum_ayristir(o: &Ozellikler) -> Option<ProfilDurumu> {
    let kisitlama = al::<String>(o, "PerformanceDegraded").filter(|k| !k.is_empty());
    Some(ProfilDurumu {
        etkin: Profil::coz(&al::<String>(o, "ActiveProfile")?),
        profiller: sozlukler(o, "Profiles").iter().filter_map(profil_al).collect(),
        kisitlama: kisitlama.map(|k| temiz_ad(&k, EN_UZUN_AD)),
        tutmalar: sozlukler(o, "ActiveProfileHolds")
            .iter()
            .filter_map(|t| {
                let kimlik = al::<String>(t, "ApplicationId").unwrap_or_default();
                Some(TutmaBilgisi { profil: profil_al(t)?, uygulama_kimligi: temiz_ad(&kimlik, EN_UZUN_AD) })
            })
            .collect(),
    })
}

fn sozlukler(o: &Ozellikler, ad: &str) -> Vec<Ozellikler> {
    al::<Vec<Ozellikler>>(o, ad).unwrap_or_default()
}

fn profil_al(o: &Ozellikler) -> Option<Profil> {
    Some(Profil::coz(&al::<String>(o, "Profile")?))
}

/// Profil kimse tutmadan zaten etkin. Başkası tutuyorsa o bırakınca değişeceği için bizimki de gerekir.
fn tutmak_gereksiz(d: &ProfilDurumu, istenen: TutulanProfil) -> bool {
    d.etkin == istenen.profil() && d.tutmalar.is_empty()
}

/// Tutulan profil. Bırakılınca ya da düşürülünce servis tutmayı kaldırır.
pub struct ProfilTutma {
    baglanti: Connection,
    cerez: u32,
    surer: Arc<AtomicBool>,
}

impl ProfilTutma {
    /// Profil zaten kalıcı olarak etkinse `None`; yapılacak iş yoktur.
    ///
    /// `uygulama_kimligi` ve `neden` başka programlarca görülebilir; kişisel bilgi konmaz.
    ///
    /// `bitince`: tutmayı biz bırakmadan servis kaldırırsa (kullanıcı profili elle değiştirdi, servis
    /// kapandı) ayrı bir iş parçacığından bir kez çağrılır.
    pub fn baslat(
        profil: TutulanProfil,
        uygulama_kimligi: &str,
        neden: &str,
        bitince: impl FnOnce() + Send + 'static,
    ) -> Result<Option<Self>, DbusHatasi> {
        let baglanti = baglan()?;
        let durum = durum_ayristir(&ozellikler(&baglanti, ADRES)?).ok_or(DbusHatasi::Yok)?;
        if tutmak_gereksiz(&durum, profil) {
            return Ok(None);
        }
        // Tutmadan önce dinlenir; araya giren bırakma sinyali kaçmaz.
        let sinyaller = MessageIterator::for_match_rule(birakma_kurali()?, &baglanti, None)?;
        let istek = (profil.ad(), neden, uygulama_kimligi);
        let yanit = baglanti.call_method(Some(ADRES.servis), ADRES.yol, Some(ADRES.arayuz), "HoldProfile", &istek)?;
        let cerez = yanit.body().deserialize()?;
        let surer = Arc::new(AtomicBool::new(true));
        let bayrak = surer.clone();
        std::thread::spawn(move || {
            birakilmayi_bekle(sinyaller, cerez);
            if bayrak.swap(false, Ordering::SeqCst) {
                bitince();
            }
        });
        Ok(Some(ProfilTutma { baglanti, cerez, surer }))
    }

    pub fn suruyor_mu(&self) -> bool {
        self.surer.load(Ordering::SeqCst)
    }

    /// Tutmayı bırakır. Servis zaten kaldırdıysa başarılı sayılır.
    pub fn birak(self) -> Result<(), DbusHatasi> {
        self.birakma_iste()
    }

    fn birakma_iste(&self) -> Result<(), DbusHatasi> {
        if !self.surer.swap(false, Ordering::SeqCst) {
            return Ok(());
        }
        self.baglanti.call_method(Some(ADRES.servis), ADRES.yol, Some(ADRES.arayuz), "ReleaseProfile", &self.cerez)?;
        Ok(())
    }
}

impl Drop for ProfilTutma {
    fn drop(&mut self) {
        let _ = self.birakma_iste();
        // Bağlantının kapanması dinleyen iş parçacığını bitirir; bırakma isteği ulaşmadıysa tutmayı da kaldırır.
        let _ = self.baglanti.clone().close();
    }
}

fn birakma_kurali() -> Result<MatchRule<'static>, DbusHatasi> {
    let kural = MatchRule::builder()
        .msg_type(message::Type::Signal)
        .sender(ADRES.servis)?
        .interface(ADRES.arayuz)?
        .member("ProfileReleased")?
        .build();
    Ok(kural)
}

/// Bizim çerezimizin sinyalinde ya da bağlantı kopunca döner.
fn birakilmayi_bekle(sinyaller: MessageIterator, cerez: u32) {
    for ileti in sinyaller {
        let Ok(ileti) = ileti else { return };
        if ileti.body().deserialize::<u32>() == Ok(cerez) {
            return;
        }
    }
}

#[cfg(test)]
mod testler {
    use super::*;
    use std::collections::HashMap;
    use std::sync::mpsc;
    use std::time::{Duration, Instant};
    use zbus::zvariant::{OwnedValue, Value};

    fn deger<'a>(d: impl Into<Value<'a>>) -> OwnedValue {
        OwnedValue::try_from(d.into()).unwrap()
    }

    #[test]
    fn durum_ayristirma() {
        let sozluk = |liste: &[(&'static str, &'static str)]| {
            liste.iter().map(|(a, d)| (*a, Value::from(*d))).collect::<HashMap<_, _>>()
        };
        let mut o = Ozellikler::new();
        assert_eq!(durum_ayristir(&o), None);
        o.insert("ActiveProfile".into(), deger("balanced"));
        o.insert("PerformanceDegraded".into(), deger(""));
        let profiller = vec![
            sozluk(&[("Profile", "power-saver"), ("Driver", "x")]),
            sozluk(&[("Driver", "adsız")]),
            sozluk(&[("Profile", "turbo\n")]),
        ];
        o.insert("Profiles".into(), deger(profiller));
        let tutma = sozluk(&[("Profile", "performance"), ("ApplicationId", "org.x"), ("Reason", "oyun")]);
        o.insert("ActiveProfileHolds".into(), deger(vec![tutma]));
        let d = durum_ayristir(&o).unwrap();
        assert_eq!(d.etkin, Profil::Dengeli);
        assert_eq!(d.profiller, [Profil::Tasarruf, Profil::Diger("turbo".into())]);
        assert_eq!(d.tutmalar, [TutmaBilgisi { profil: Profil::Performans, uygulama_kimligi: "org.x".into() }]);
        assert_eq!(d.kisitlama, None);
        // Yanlış türdeki liste paniklemez.
        o.insert("Profiles".into(), deger(5u32));
        assert!(durum_ayristir(&o).unwrap().profiller.is_empty());
    }

    #[test]
    fn zaten_etkin_profil_tutulmaz() {
        let bilgi = TutmaBilgisi { profil: Profil::Performans, uygulama_kimligi: "x".into() };
        let durum = |etkin, tutmalar| ProfilDurumu { etkin, profiller: vec![], kisitlama: None, tutmalar };
        let istenen = TutulanProfil::Performans;
        assert!(tutmak_gereksiz(&durum(Profil::Performans, vec![]), istenen));
        assert!(!tutmak_gereksiz(&durum(Profil::Performans, vec![bilgi]), istenen));
        assert!(!tutmak_gereksiz(&durum(Profil::Dengeli, vec![]), istenen));
    }

    fn bekle(kosul: impl Fn() -> bool) -> bool {
        let bas = Instant::now();
        while bas.elapsed() < Duration::from_secs(3) {
            if kosul() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        false
    }

    /// Yalnız "balanced" etkinken çalışır: servis tutma kalkınca oraya döner. Başka profilde deneme,
    /// makinenin etkin profilini değiştirebilir.
    #[test]
    #[ignore = "canlı power-profiles-daemon ister"]
    fn canli_tut_birak_ve_kopma() {
        const KIMLIK: &str = "sysblackbox.test";
        let once = durum_oku().unwrap();
        println!("önce: {once:?}");
        assert_eq!(once.etkin, Profil::Dengeli, "canlı deneme yalnız balanced profilindeyken yapılır");
        assert!(once.tutmalar.is_empty(), "başka program profil tutuyor");
        let bizimki = || durum_oku().unwrap().tutmalar.iter().filter(|t| t.uygulama_kimligi == KIMLIK).count();

        // 1. Açıkça bırakma; `bitince` çağrılmaz, dinleyen iş parçacığı biter.
        let (gonder, al) = mpsc::channel::<()>();
        let t = ProfilTutma::baslat(TutulanProfil::Performans, KIMLIK, "test", move || {
            let _ = gonder.send(());
        })
        .unwrap()
        .unwrap();
        assert_eq!((bizimki(), t.suruyor_mu()), (1, true));
        t.birak().unwrap();
        assert!(bekle(|| bizimki() == 0));
        // Kanalın kopması, kapanışın çağrılmadan düştüğünü yani iş parçacığının bittiğini gösterir.
        assert_eq!(al.recv_timeout(Duration::from_secs(3)), Err(mpsc::RecvTimeoutError::Disconnected));

        // 2. Çökme benzetimi: bırakma istenmeden bağlantı kapanır.
        let (gonder, al) = mpsc::channel::<()>();
        let t = ProfilTutma::baslat(TutulanProfil::Performans, KIMLIK, "test", move || {
            let _ = gonder.send(());
        })
        .unwrap()
        .unwrap();
        assert_eq!(bizimki(), 1);
        t.baglanti.clone().close().unwrap();
        assert!(bekle(|| bizimki() == 0), "bağlantı kapandı ama tutma kalkmadı");
        assert_eq!(al.recv_timeout(Duration::from_secs(3)), Ok(()));
        assert!(!t.suruyor_mu());
        drop(t);

        let sonra = durum_oku().unwrap();
        println!("sonra: {sonra:?}");
        assert_eq!(once, sonra);
    }
}
