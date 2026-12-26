//! Oyun modu için güç profili: power-profiles-daemon.
//!
//! Kalıcı profil (`ActiveProfile`) hiç yazılmaz; `HoldProfile` ile geçici tutulur. Tutma, onu açan D-Bus
//! bağlantısına bağlıdır: program çökse bile servis tutmayı kendisi kaldırır.
//!
//! DİKKAT: 0.10.1 sürümünde (Ubuntu 22.04) son tutma kalkınca servis, açılışta dosyadan yüklediği profile
//! değil "balanced"a döndü (2026-12-27, tek deneme). Bu yüzden oyun modu yalnız "balanced" etkinken başlar
//! ve testler gerçek servise dokunmaz.

use crate::dbus::{al, baglan, ozellikler, Adres, DbusHatasi, Ozellikler};
use ortak::kayit::temiz_ad;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::task::{Context, Poll, Waker};
use zbus::blocking::{Connection, MessageIterator};
use zbus::export::futures_core::Stream;
use zbus::message::{Message, Type};

const ADRES: Adres<'static> =
    Adres { servis: "net.hadess.PowerProfiles", yol: "/net/hadess/PowerProfiles", arayuz: "net.hadess.PowerProfiles" };
const VERI_YOLU: Adres<'static> =
    Adres { servis: "org.freedesktop.DBus", yol: "/org/freedesktop/DBus", arayuz: "org.freedesktop.DBus" };
const PERFORMANS: &str = "performance";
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

/// Oyun modunu başlatma sonucu; pencere başlamama nedenini buradan yazar.
pub enum TutmaSonucu {
    Basladi(ProfilTutma),
    /// Performans profili kalıcı olarak seçili; yapılacak iş yok.
    ZatenEtkin,
    UygunDegil(Engel),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Engel {
    /// Etkin profil "balanced" değil; oyun modu bitince bu profile dönülemeyebilir.
    BaskaProfil(Profil),
    BaskasiTutuyor,
    /// Makinede performans profili yok.
    PerformansYok,
    /// Tam başlarken profil değişti; tutma geri bırakıldı.
    ProfilDegisti,
}

/// `None`: başlayabilir.
fn engel_bul(d: &ProfilDurumu) -> Option<TutmaSonucu> {
    let engel = if !d.tutmalar.is_empty() {
        Engel::BaskasiTutuyor
    } else if d.etkin == Profil::Performans {
        return Some(TutmaSonucu::ZatenEtkin);
    } else if d.etkin != Profil::Dengeli {
        Engel::BaskaProfil(d.etkin.clone())
    } else if !d.profiller.contains(&Profil::Performans) {
        Engel::PerformansYok
    } else {
        return None;
    };
    Some(TutmaSonucu::UygunDegil(engel))
}

/// Tutulan performans profili. Bırakılınca ya da düşürülünce servis tutmayı kaldırır.
pub struct ProfilTutma {
    baglanti: Connection,
    sahip: String,
    cerez: u32,
    surer: Arc<AtomicBool>,
}

impl ProfilTutma {
    /// `uygulama_kimligi` ve `neden` başka programlarca görülebilir; kişisel bilgi konmaz.
    ///
    /// `bitince`: tutma biz bırakmadan biterse (kullanıcı profili elle değiştirdi, servis kapandı) ayrı bir
    /// iş parçacığından bir kez çağrılır.
    pub fn baslat(
        uygulama_kimligi: &str,
        neden: &str,
        bitince: impl FnOnce() + Send + 'static,
    ) -> Result<TutmaSonucu, DbusHatasi> {
        Self::baglantida_baslat(baglan()?, uygulama_kimligi, neden, bitince)
    }

    fn baglantida_baslat(
        baglanti: Connection,
        uygulama_kimligi: &str,
        neden: &str,
        bitince: impl FnOnce() + Send + 'static,
    ) -> Result<TutmaSonucu, DbusHatasi> {
        // Denetimden önce dinlenir; denetim ile tutma arasındaki değişiklik kaçmaz.
        for kural in kurallar() {
            cagir(&baglanti, VERI_YOLU, "AddMatch", &kural)?;
        }
        let mut iletiler = MessageIterator::from(&baglanti);
        // İlk okuma, kapalıysa servisi başlatır. Sonrası adın o anki sahibiyle konuşur.
        ozellikler(&baglanti, ADRES)?;
        let sahip: String = cagir(&baglanti, VERI_YOLU, "GetNameOwner", &ADRES.servis)?.body().deserialize()?;
        let servis = Adres { servis: &sahip, ..ADRES };
        let durum = || durum_ayristir(&ozellikler(&baglanti, servis)?).ok_or(DbusHatasi::Yok);

        if let Some(sonuc) = engel_bul(&durum()?) {
            return Ok(sonuc);
        }
        // Denetimden eski sinyaller, denetimin gördüğü durumda zaten var.
        bekleyenler(&mut iletiler);

        let istek = (PERFORMANS, neden, uygulama_kimligi);
        let cerez = cagir(&baglanti, servis, "HoldProfile", &istek)?.body().deserialize()?;
        // Buradan sonra her erken dönüşte `Drop` tutmayı bırakır.
        let tutma = ProfilTutma { baglanti: baglanti.clone(), sahip: sahip.clone(), cerez, surer: Arc::default() };
        tutma.surer.store(true, Ordering::SeqCst);

        // Servisin sinyalleri bu yanıttan önce kuyruğa girer; boşluktaki bütün değişiklikler görülür.
        let sonra = durum()?;
        let degisti = bekleyenler(&mut iletiler).iter().any(|i| tutma_bitti_mi(i, &sahip, cerez));
        if degisti || sonra.etkin != Profil::Performans {
            return Ok(TutmaSonucu::UygunDegil(Engel::ProfilDegisti));
        }
        if sonra.tutmalar.len() != 1 {
            return Ok(TutmaSonucu::UygunDegil(Engel::BaskasiTutuyor));
        }

        let bayrak = tutma.surer.clone();
        std::thread::spawn(move || {
            // Bağlantı kopunca da biter.
            for ileti in iletiler {
                if ileti.map_or(true, |i| tutma_bitti_mi(&i, &sahip, cerez)) {
                    break;
                }
            }
            if bayrak.swap(false, Ordering::SeqCst) {
                // Servis tutmayı saymayı sürdürüyorsa bağlantıyla birlikte kalkar.
                let _ = baglanti.close();
                bitince();
            }
        });
        Ok(TutmaSonucu::Basladi(tutma))
    }

    pub fn suruyor_mu(&self) -> bool {
        self.surer.load(Ordering::SeqCst)
    }

    /// Tutmayı bırakır. Tutma zaten bittiyse başarılı sayılır.
    pub fn birak(self) -> Result<(), DbusHatasi> {
        self.birakma_iste()
    }

    fn birakma_iste(&self) -> Result<(), DbusHatasi> {
        if !self.surer.swap(false, Ordering::SeqCst) {
            return Ok(());
        }
        let servis = Adres { servis: &self.sahip, ..ADRES };
        match cagir(&self.baglanti, servis, "ReleaseProfile", &self.cerez) {
            // Çerez artık tanınmıyor ya da servis kapanmış: tutma kalkmış demektir.
            Ok(_) | Err(DbusHatasi::Yok | DbusHatasi::ServisYok) => Ok(()),
            Err(h) => Err(h),
        }
    }
}

impl Drop for ProfilTutma {
    fn drop(&mut self) {
        let _ = self.birakma_iste();
        // Bağlantının kapanması dinleyen iş parçacığını bitirir; bırakma isteği ulaşmadıysa tutmayı da kaldırır.
        let _ = self.baglanti.clone().close();
    }
}

fn cagir<B>(b: &Connection, a: Adres, islev: &str, istek: &B) -> Result<Message, DbusHatasi>
where
    B: serde::Serialize + zbus::zvariant::DynamicType,
{
    Ok(b.call_method(Some(a.servis), a.yol, Some(a.arayuz), islev, istek)?)
}

fn kurallar() -> [String; 2] {
    let Adres { servis, yol, .. } = ADRES;
    [
        format!("type='signal',sender='{servis}',path='{yol}'"),
        format!("type='signal',sender='org.freedesktop.DBus',member='NameOwnerChanged',arg0='{servis}'"),
    ]
}

/// Kuyruktaki iletiler; yenisi beklenmez. Kaç ileti beklediği, aynı yerden okuyan bir kopyayla sayılır.
fn bekleyenler(iletiler: &mut MessageIterator) -> Vec<Message> {
    let mut kopya = iletiler.clone().into_inner();
    let mut baglam = Context::from_waker(Waker::noop());
    let mut adet = 0;
    while let Poll::Ready(Some(_)) = Pin::new(&mut kopya).poll_next(&mut baglam) {
        adet += 1;
    }
    iletiler.take(adet).filter_map(Result::ok).collect()
}

/// Kullanıcının profili değiştirmesi, servisin tutmayı kaldırması ya da servisin kapanması.
fn tutma_bitti_mi(ileti: &Message, sahip: &str, cerez: u32) -> bool {
    let baslik = ileti.header();
    if baslik.message_type() != Type::Signal {
        return false;
    }
    let gonderen = baslik.sender().map(|g| g.as_str());
    let govde = ileti.body();
    match baslik.member().map(|m| m.as_str()) {
        Some("NameOwnerChanged") if gonderen == Some(VERI_YOLU.servis) => {
            govde.deserialize::<(&str, &str, &str)>().is_ok_and(|(ad, _, _)| ad == ADRES.servis)
        }
        // Başka program bize sahte sinyal yollayabilir; yalnız servisinki sayılır.
        _ if gonderen != Some(sahip) => false,
        Some("ProfileReleased") => govde.deserialize::<u32>() == Ok(cerez),
        Some("PropertiesChanged") => govde
            .deserialize::<(String, Ozellikler, Vec<String>)>()
            .is_ok_and(|(_, o, _)| al::<String>(&o, "ActiveProfile").is_some_and(|p| p != PERFORMANS)),
        _ => false,
    }
}

#[cfg(test)]
mod testler {
    use super::*;
    use std::collections::HashMap;
    use std::io::{BufRead, BufReader};
    use std::process::{Child, Command, Stdio};
    use std::sync::{mpsc, Mutex, MutexGuard};
    use std::time::{Duration, Instant};
    use zbus::blocking::connection::Builder;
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
    fn hangi_durumda_baslar() {
        use Profil::{Dengeli, Performans, Tasarruf};
        let bak = |etkin: Profil, tutan: bool, profiller: &[Profil]| {
            let bilgi = TutmaBilgisi { profil: Performans, uygulama_kimligi: "x".into() };
            let tutmalar = if tutan { vec![bilgi] } else { vec![] };
            engel_bul(&ProfilDurumu { etkin, profiller: profiller.to_vec(), kisitlama: None, tutmalar })
        };
        let engel = |s| match s {
            Some(TutmaSonucu::UygunDegil(e)) => e,
            _ => panic!("engel beklendi"),
        };
        let hepsi = [Tasarruf, Dengeli, Performans];
        assert!(bak(Dengeli, false, &hepsi).is_none());
        assert!(matches!(bak(Performans, false, &hepsi), Some(TutmaSonucu::ZatenEtkin)));
        assert_eq!(engel(bak(Tasarruf, false, &hepsi)), Engel::BaskaProfil(Tasarruf));
        assert_eq!(engel(bak(Performans, true, &hepsi)), Engel::BaskasiTutuyor);
        assert_eq!(engel(bak(Dengeli, true, &hepsi)), Engel::BaskasiTutuyor);
        assert_eq!(engel(bak(Dengeli, false, &hepsi[..2])), Engel::PerformansYok);
    }

    /// Testin kendi veri yolu. Sistem ve oturum veri yoluna hiç bağlanılmaz.
    struct OzelYol {
        surec: Child,
        adres: String,
    }

    impl OzelYol {
        fn ac() -> Self {
            let mut surec = Command::new("dbus-daemon")
                .args(["--session", "--nofork", "--nopidfile", "--print-address=1"])
                .stdout(Stdio::piped())
                .spawn()
                .expect("test için dbus-daemon gerekir");
            let mut adres = String::new();
            BufReader::new(surec.stdout.take().unwrap()).read_line(&mut adres).unwrap();
            OzelYol { surec, adres: adres.trim().to_owned() }
        }

        fn baglan(&self) -> Connection {
            let sure = Duration::from_secs(5);
            Builder::address(self.adres.as_str()).unwrap().method_timeout(sure).build().unwrap()
        }
    }

    impl Drop for OzelYol {
        fn drop(&mut self) {
            let _ = self.surec.kill();
            let _ = self.surec.wait();
        }
    }

    #[derive(Default)]
    struct Durum {
        etkin: String,
        tutmalar: Vec<u32>,
        cagrilar: Vec<String>,
        /// Denetim ile tutma arasında yapılacak elle değişiklik.
        arada: Option<&'static str>,
        /// Denetim ile tutma arasında başka program da tutsun.
        arada_tutan: bool,
    }

    /// power-profiles-daemon taklidi; gelen çağrıları kaydeder.
    #[derive(Clone)]
    struct SahteServis {
        baglanti: Connection,
        durum: Arc<Mutex<Durum>>,
    }

    impl SahteServis {
        fn ac(yol: &OzelYol, etkin: &str) -> Self {
            let baglanti = yol.baglan();
            let durum = Durum { etkin: etkin.into(), ..Durum::default() };
            let servis = SahteServis { baglanti, durum: Arc::new(Mutex::new(durum)) };
            let iletiler = MessageIterator::from(&servis.baglanti);
            servis.baglanti.request_name(ADRES.servis).unwrap();
            let kopya = servis.clone();
            std::thread::spawn(move || {
                for ileti in iletiler.map_while(Result::ok) {
                    if ileti.header().message_type() == Type::MethodCall {
                        kopya.yanitla(&ileti);
                    }
                }
            });
            servis
        }

        fn d(&self) -> MutexGuard<'_, Durum> {
            self.durum.lock().unwrap()
        }

        fn yanitla(&self, ileti: &Message) {
            let baslik = ileti.header();
            let islev = baslik.member().unwrap().to_string();
            self.d().cagrilar.push(islev.clone());
            match islev.as_str() {
                "GetAll" => self.baglanti.reply(&baslik, &self.ozellikler()).unwrap(),
                "HoldProfile" => {
                    let (profil, _, _): (String, String, String) = ileti.body().deserialize().unwrap();
                    let arada = self.d().arada.take();
                    if let Some(p) = arada {
                        self.elle_degistir(p);
                    }
                    let tutan = self.d().arada_tutan;
                    self.d().tutmalar.extend(tutan.then_some(99));
                    self.d().tutmalar.push(7);
                    self.profil_yay(&profil);
                    self.baglanti.reply(&baslik, &7u32).unwrap();
                }
                "ReleaseProfile" => {
                    let cerez: u32 = ileti.body().deserialize().unwrap();
                    self.d().tutmalar.retain(|t| *t != cerez);
                    self.profil_yay("balanced");
                    self.baglanti.reply(&baslik, &()).unwrap();
                }
                _ => self.baglanti.reply_error(&baslik, "org.test.Yok", &"").unwrap(),
            }
        }

        fn ozellikler(&self) -> HashMap<&'static str, OwnedValue> {
            let d = self.d();
            let profil = |p: &str| HashMap::from([("Profile", Value::from(p.to_owned()))]);
            let tutmalar: Vec<_> = d.tutmalar.iter().map(|_| profil(PERFORMANS)).collect();
            HashMap::from([
                ("ActiveProfile", deger(d.etkin.clone())),
                ("Profiles", deger(vec![profil("balanced"), profil(PERFORMANS)])),
                ("ActiveProfileHolds", deger(tutmalar)),
            ])
        }

        fn profil_yay(&self, profil: &str) {
            self.d().etkin = profil.into();
            let degisen = HashMap::from([("ActiveProfile", Value::from(profil))]);
            let govde = (ADRES.arayuz, degisen, Vec::<String>::new());
            let yok = None::<&str>;
            let arayuz = "org.freedesktop.DBus.Properties";
            self.baglanti.emit_signal(yok, ADRES.yol, arayuz, "PropertiesChanged", &govde).unwrap();
        }

        fn birakildi_yay(&self, cerez: u32) {
            self.baglanti.emit_signal(None::<&str>, ADRES.yol, ADRES.arayuz, "ProfileReleased", &cerez).unwrap();
        }

        /// Gerçek serviste elle seçim bütün tutmaları kaldırır.
        fn elle_degistir(&self, profil: &str) {
            self.d().tutmalar.clear();
            self.profil_yay(profil);
        }

        fn kac(&self, islev: &str) -> usize {
            self.d().cagrilar.iter().filter(|c| *c == islev).count()
        }
    }

    type Haber = mpsc::Receiver<()>;

    fn dene(yol: &OzelYol) -> (TutmaSonucu, Haber, String) {
        let (gonder, al) = mpsc::channel();
        let b = yol.baglan();
        let ad = b.unique_name().unwrap().to_string();
        let bitince = move || gonder.send(()).unwrap();
        (ProfilTutma::baglantida_baslat(b, "org.test", "oyun", bitince).unwrap(), al, ad)
    }

    fn baslamis(yol: &OzelYol) -> (ProfilTutma, Haber, String) {
        match dene(yol) {
            (TutmaSonucu::Basladi(t), al, ad) => (t, al, ad),
            _ => panic!("başlamalıydı"),
        }
    }

    fn engellenmis(yol: &OzelYol) -> Engel {
        match dene(yol).0 {
            TutmaSonucu::UygunDegil(e) => e,
            _ => panic!("engellenmeliydi"),
        }
    }

    const SURE: Duration = Duration::from_secs(3);

    /// Bağlantı veri yolundan düştü mü; gerçek servis tutmayı buna bakarak kaldırır.
    fn koptu(yol: &OzelYol, ad: &str) -> bool {
        let b = yol.baglan();
        let bas = Instant::now();
        while bas.elapsed() < SURE {
            let var: bool = cagir(&b, VERI_YOLU, "NameHasOwner", &ad).unwrap().body().deserialize().unwrap();
            if !var {
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        false
    }

    #[test]
    fn tut_ve_birak() {
        let yol = OzelYol::ac();
        let s = SahteServis::ac(&yol, "balanced");
        let (t, al, ad) = baslamis(&yol);
        assert!(t.suruyor_mu() && s.d().etkin == PERFORMANS);
        // Başka çerezin sinyali ve başka programın sahte sinyali bizi bitirmez.
        s.birakildi_yay(8);
        let yabanci = yol.baglan();
        yabanci.emit_signal(None::<&str>, ADRES.yol, ADRES.arayuz, "ProfileReleased", &7u32).unwrap();
        yabanci.emit_signal(Some(ad.as_str()), ADRES.yol, ADRES.arayuz, "ProfileReleased", &7u32).unwrap();
        assert_eq!(al.recv_timeout(Duration::from_millis(200)), Err(mpsc::RecvTimeoutError::Timeout));
        assert!(t.suruyor_mu());
        t.birak().unwrap();
        // Kanal haber vermeden kapanır: dinleyen iş parçacığı bitmiştir.
        assert_eq!(al.recv_timeout(SURE), Err(mpsc::RecvTimeoutError::Disconnected));
        assert!(koptu(&yol, &ad));
        assert_eq!((s.kac("ReleaseProfile"), s.kac("Set"), s.d().tutmalar.len()), (1, 0, 0));
    }

    #[test]
    fn uygun_olmayan_profilde_hic_tutulmaz() {
        let yol = OzelYol::ac();
        let s = SahteServis::ac(&yol, PERFORMANS);
        assert!(matches!(dene(&yol).0, TutmaSonucu::ZatenEtkin));
        s.d().etkin = "power-saver".into();
        assert_eq!(engellenmis(&yol), Engel::BaskaProfil(Profil::Tasarruf));
        s.d().etkin = "balanced".into();
        s.d().tutmalar.push(1);
        assert_eq!(engellenmis(&yol), Engel::BaskasiTutuyor);
        assert_eq!(s.kac("HoldProfile"), 0);
    }

    #[test]
    fn arada_degisen_profil_ve_araya_giren_tutma() {
        let yol = OzelYol::ac();
        let s = SahteServis::ac(&yol, "balanced");
        // Tutma sonrası etkin profil yine "performance"tır; değişiklik yalnız sinyalden anlaşılır.
        s.d().arada = Some("power-saver");
        assert_eq!(engellenmis(&yol), Engel::ProfilDegisti);
        assert_eq!((s.kac("ReleaseProfile"), s.d().tutmalar.len()), (1, 0));
        s.d().arada_tutan = true;
        assert_eq!(engellenmis(&yol), Engel::BaskasiTutuyor);
        assert_eq!((s.kac("ReleaseProfile"), s.d().tutmalar.clone()), (2, vec![99]));
    }

    #[test]
    fn elle_degisiklik_birakma_sinyali_ve_servisin_kapanmasi_tutmayi_bitirir() {
        type Olay = fn(&SahteServis);
        let olaylar: [Olay; 3] = [
            |s| s.elle_degistir("power-saver"),
            |s| s.birakildi_yay(7),
            |s| s.baglanti.clone().close().unwrap(),
        ];
        for olay in olaylar {
            let yol = OzelYol::ac();
            let s = SahteServis::ac(&yol, "balanced");
            let (t, al, ad) = baslamis(&yol);
            olay(&s);
            assert_eq!(al.recv_timeout(SURE), Ok(()));
            assert!(!t.suruyor_mu() && koptu(&yol, &ad));
            // Kullanıcının seçimi bozulmasın diye bırakma isteği yollanmaz.
            t.birak().unwrap();
            assert_eq!(s.kac("ReleaseProfile"), 0);
        }
    }

    #[test]
    fn servis_yoksa() {
        let yol = OzelYol::ac();
        let sonuc = ProfilTutma::baglantida_baslat(yol.baglan(), "org.test", "oyun", || ());
        assert!(matches!(sonuc, Err(DbusHatasi::ServisYok)));
    }
}
