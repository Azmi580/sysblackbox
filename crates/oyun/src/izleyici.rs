//! Kayıt klasörünü izleme ve kayıt dosyası okuma.
//!
//! Dosya adı her sürümde `<program>_YYYY-AA-GG_SS-DD-SN.csv`. Addaki yerel saat 0.6.9 ve sonrasında
//! kaydın başlangıcı, öncesinde bitişidir. 0.6.7'den beri kayıt durdurulunca yanına `_summary.csv` yazılır;
//! oyun kayıt durdurulmadan kapanırsa yazılmaz.
//!
//! Yalnız verilen klasörün kendisine bakılır. Sembolik bağ, klasör, boru gibi olağan dosya olmayan
//! hiçbir şey açılmaz. İş parçacığı ve bekleme yoktur; çağıran istediği aralıkla `yokla` der.

use std::ffi::OsStr;
use std::fs::{self, File, Metadata, OpenOptions};
use std::io::{self, Read};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::bicim::{Cozucu, Ornek, Satir};

const EN_BUYUK_SATIR: usize = 4096;
const DAMGA_BOYU: usize = 19;
/// Linux'ta O_NONBLOCK (x86 ve ARM): yol son anda boruya dönüşürse açma takılmasın.
const BEKLEMEDEN_AC: i32 = 0o4000;

#[derive(Debug, Clone, PartialEq)]
pub struct Sinir {
    /// Dosyanın bundan sonrası okunmaz.
    pub en_buyuk_dosya: u64,
    /// Bir yoklamada okunan en çok bayt; kalanı sonraki yoklamaya kalır.
    pub yoklama_basina: usize,
    /// Bir kayıttan alınan en çok örnek; her biri bellekte 16 bayt.
    pub en_cok_ornek: usize,
    /// Dosyaya bu kadar süre yazılmazsa kayıt durgun sayılır.
    pub durgun: Duration,
    /// Yazan süreç hiç görülemediyse (başka kullanıcının süreci, korumalı oyun) bitmiş saymak için gereken sessizlik.
    pub terk: Duration,
    /// Yazan süreç yaşasa da bitmiş saymak için gereken sessizlik: oyunun açtığı yardımcı program
    /// dosyayı devralıp oyundan sonra da açık tutabilir.
    pub en_uzun_sessizlik: Duration,
}

impl Default for Sinir {
    fn default() -> Self {
        Self {
            en_buyuk_dosya: 512 * 1024 * 1024,
            yoklama_basina: 4 * 1024 * 1024,
            en_cok_ornek: 4_000_000,
            durgun: Duration::from_secs(5),
            terk: Duration::from_secs(60),
            en_uzun_sessizlik: Duration::from_secs(600),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Durum {
    #[default]
    KayitYok,
    Yaziliyor,
    /// Bir süredir yazılmıyor: oyun kapanmış, duraklamış ya da yükleme ekranında olabilir.
    Durgun,
    /// MangoHud özet dosyasını yazmış ya da kaydı yazan süreç kapanmış. Oyun kayıt durdurulmadan
    /// kapanırsa özet yazılmaz. Kayıt yeniden uzarsa durum `Yaziliyor`a döner.
    Bitti,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Yoklama {
    pub durum: Durum,
    pub dosya: Option<PathBuf>,
    /// Dosya adındaki program adı. Güvenilmez metindir, düz yazı olarak gösterilmeli.
    pub oyun: Option<String>,
    /// Önceki yoklamalarda alınan örnekler artık geçersiz: başka dosya, kesilmiş dosya ya da yeni kayıt.
    pub yeni_kayit: bool,
    /// Son yoklamadan beri eklenenler.
    pub ornekler: Vec<Ornek>,
    /// Bkz. `Kayit::baslangic_ms`.
    pub baslangic_ms: Option<u64>,
    /// Okunacak veri kaldı; beklemeden yeniden yoklanabilir.
    pub devami_var: bool,
    /// Dosya ya da örnek sınırına gelindi, gerisi okunmuyor.
    pub sinir_asildi: bool,
}

/// Baştan sona okunmuş kayıt.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Kayit {
    pub oyun: Option<String>,
    pub ornekler: Vec<Ornek>,
    /// `gecen_ns = 0` anının Unix zamanı: dosyanın son yazılma anı eksi son örneğin geçen süresi.
    /// Dosya sonradan kopyalanıp zamanı değiştiyse yanlıştır. Son satır örnek değilse `None`.
    pub baslangic_ms: Option<u64>,
    pub atlanan_satir: u64,
    pub sinir_asildi: bool,
}

/// `<program>_<tarih>.csv` ise program ve tarih. Özet dosyaları tarihle bitmediğinden elenir.
fn ad_coz(ad: &OsStr) -> Option<(&[u8], &[u8])> {
    let govde = ad.as_bytes().strip_suffix(b".csv")?;
    let ayrim = govde.len().checked_sub(DAMGA_BOYU + 1)?;
    let (oyun, damga) = (&govde[..ayrim], &govde[ayrim + 1..]);
    let uygun = damga.iter().zip(b"dddd-dd-dd_dd-dd-dd").all(|(h, k)| if *k == b'd' { h.is_ascii_digit() } else { h == k });
    (govde[ayrim] == b'_' && !oyun.is_empty() && uygun).then_some((oyun, damga))
}

/// Dosya yolundaki program adı; MangoHud kaydı adı değilse `None`.
pub fn oyun_adi(yol: &Path) -> Option<String> {
    Some(String::from_utf8_lossy(ad_coz(yol.file_name()?)?.0).into_owned())
}

/// Bitmiş ya da süren kaydı baştan okur. Büyük dosyada uzun sürebilir; arayüz iş parçacığında çağrılmamalı.
pub fn kayit_oku(yol: &Path, sinir: &Sinir) -> io::Result<Kayit> {
    let mut o = Okuyucu::ac(yol, &fs::symlink_metadata(yol)?)?;
    let mut k = Kayit { oyun: oyun_adi(yol), ..Default::default() };
    loop {
        let p = o.oku(sinir)?;
        if p.bastan {
            k.ornekler.clear();
        }
        k.ornekler.extend(p.ornekler);
        if !p.devami_var {
            k.baslangic_ms = o.baslangic_ms;
            k.atlanan_satir = o.cozucu.atlanan();
            k.sinir_asildi = o.sinir_asildi;
            return Ok(k);
        }
    }
}

struct Okuyucu {
    dosya: File,
    kimlik: (u64, u64),
    okunan: u64,
    /// Satır sonu henüz gelmemiş baytlar.
    kalan: Vec<u8>,
    /// Çok uzun satırın sonu bekleniyor.
    atliyor: bool,
    cozucu: Cozucu,
    alinan: usize,
    sinir_asildi: bool,
    baslangic_ms: Option<u64>,
}

#[derive(Default)]
struct Parca {
    ornekler: Vec<Ornek>,
    bastan: bool,
    devami_var: bool,
}

fn kimlik(m: &Metadata) -> (u64, u64) {
    (m.dev(), m.ino())
}

impl Okuyucu {
    /// `beklenen`: yolun bağ izlenmeden okunan bilgisi. Açılan dosya o değilse araya bir bağ girmiştir.
    fn ac(yol: &Path, beklenen: &Metadata) -> io::Result<Self> {
        let red = || io::Error::new(io::ErrorKind::InvalidInput, "olağan dosya değil");
        if !beklenen.is_file() {
            return Err(red());
        }
        let dosya = OpenOptions::new().read(true).custom_flags(BEKLEMEDEN_AC).open(yol)?;
        let m = dosya.metadata()?;
        if !m.is_file() || kimlik(&m) != kimlik(beklenen) {
            return Err(red());
        }
        Ok(Self {
            dosya,
            kimlik: kimlik(&m),
            okunan: 0,
            kalan: Vec::new(),
            atliyor: false,
            cozucu: Cozucu::default(),
            alinan: 0,
            sinir_asildi: false,
            baslangic_ms: None,
        })
    }

    fn oku(&mut self, sinir: &Sinir) -> io::Result<Parca> {
        let mut p = Parca::default();
        let m = self.dosya.metadata()?;
        if m.len() < self.okunan {
            io::Seek::rewind(&mut self.dosya)?;
            self.okunan = 0;
            self.kalan.clear();
            self.atliyor = false;
            self.cozucu = Cozucu::default();
            self.alinan = 0;
            self.sinir_asildi = false;
            self.baslangic_ms = None;
            p.bastan = true;
        }
        // Yalnız ölçülen boya kadar okunur ki son satır ile son yazılma anı aynı yazmaya ait olsun.
        let hedef = m.len().min(sinir.en_buyuk_dosya);
        let istenen = hedef.saturating_sub(self.okunan).min(sinir.yoklama_basina.max(1) as u64);
        let mut tampon = Vec::new();
        (&self.dosya).take(istenen).read_to_end(&mut tampon)?;
        self.okunan += tampon.len() as u64;

        let mut son_ornek = None;
        for parca in tampon.split_inclusive(|b| *b == b'\n') {
            let (govde, bitti) = match parca.strip_suffix(b"\n") {
                Some(g) => (g, true),
                None => (parca, false),
            };
            if !self.atliyor && self.kalan.len() + govde.len() > EN_BUYUK_SATIR {
                self.atliyor = true;
                self.kalan = Vec::new();
            }
            if !self.atliyor {
                self.kalan.extend_from_slice(govde);
            }
            son_ornek = None;
            if !bitti || std::mem::take(&mut self.atliyor) {
                continue;
            }
            match self.cozucu.satir(&self.kalan) {
                Satir::Baslik => {
                    p.ornekler.clear();
                    p.bastan = true;
                    self.alinan = 0;
                    self.sinir_asildi = false;
                    self.baslangic_ms = None;
                }
                Satir::Ornek(o) if self.alinan < sinir.en_cok_ornek => {
                    p.ornekler.push(o);
                    self.alinan += 1;
                    son_ornek = Some(o);
                }
                Satir::Ornek(_) => self.sinir_asildi = true,
                Satir::Atlandi => {}
            }
            self.kalan.clear();
        }
        if let Some(o) = son_ornek.filter(|_| self.okunan == m.len()) {
            self.baslangic_ms = unix_ms(&m).and_then(|t| t.checked_sub(o.gecen_ns / 1_000_000));
        }
        self.sinir_asildi |= self.okunan >= sinir.en_buyuk_dosya && m.len() > sinir.en_buyuk_dosya;
        p.devami_var = !tampon.is_empty() && self.okunan < hedef;
        Ok(p)
    }
}

fn unix_ms(m: &Metadata) -> Option<u64> {
    u64::try_from(m.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_millis()).ok()
}

struct Aday {
    yol: PathBuf,
    bilgi: Metadata,
    /// Yazılan kayıtlar önce; aralarında en son başlayan. Hiçbiri yazılmıyorsa en son yazılmış olan.
    sira: (bool, Vec<u8>, SystemTime),
    /// Son yazmadan beri geçen süre; dosya gelecekte görünüyorsa en büyük değer.
    sessiz: Duration,
}

/// Kaydı yazan süreç. Klasör `/proc` taraması pahalı olduğundan bulunan yer saklanır.
#[derive(Default)]
struct Yazan {
    arandi: bool,
    /// `/proc/<pid>/fd/<no>`
    yer: Option<PathBuf>,
    /// Bitti denildiğindeki dosya boyu; dosya uzamadıkça yeniden aranmaz.
    bitti: Option<u64>,
}

impl Yazan {
    fn ara(&mut self, o: &Okuyucu) -> bool {
        self.arandi = true;
        let bulunan = yazan_bul(o.kimlik);
        let var = bulunan.is_some();
        // Kapanan yazanın yeri silinmez: bir kez görüldüyse yokluğu kanıttır.
        self.yer = bulunan.or(self.yer.take());
        var
    }

    fn durum(&mut self, o: &Okuyucu, yaziliyor: bool, sessiz: Duration, sinir: &Sinir) -> Durum {
        if yaziliyor {
            self.bitti = None;
            if !self.arandi {
                self.ara(o);
            }
            return Durum::Yaziliyor;
        }
        if self.bitti == Some(o.okunan) {
            return Durum::Bitti;
        }
        let suruyor = sessiz < sinir.en_uzun_sessizlik
            && match &self.yer {
                Some(y) => yaziyor(y, o.kimlik) || self.ara(o),
                None if self.arandi && sessiz < sinir.terk => true,
                None => self.ara(o) || sessiz < sinir.terk,
            };
        if suruyor {
            return Durum::Durgun;
        }
        self.bitti = Some(o.okunan);
        Durum::Bitti
    }
}

pub struct Izleyici {
    klasor: PathBuf,
    sinir: Sinir,
    acik: Option<(PathBuf, Okuyucu, Yazan)>,
}

impl Izleyici {
    pub fn yeni(klasor: impl Into<PathBuf>, sinir: Sinir) -> Self {
        Self { klasor: klasor.into(), sinir, acik: None }
    }

    /// Klasör ya da dosya okunamıyorsa hata döner; sonraki çağrı yeniden dener.
    pub fn yokla(&mut self) -> io::Result<Yoklama> {
        self.yokla_an(SystemTime::now())
    }

    fn yokla_an(&mut self, simdi: SystemTime) -> io::Result<Yoklama> {
        let vardi = self.acik.is_some();
        let Some(aday) = self.en_yeni(simdi)? else {
            self.acik = None;
            return Ok(Yoklama { yeni_kayit: vardi, ..Default::default() });
        };
        let ayni = self.acik.as_ref().is_some_and(|(y, o, _)| *y == aday.yol && o.kimlik == kimlik(&aday.bilgi));
        if !ayni {
            self.acik = None;
            let o = match Okuyucu::ac(&aday.yol, &aday.bilgi) {
                Ok(o) => o,
                // Listeleme ile açma arasında silinmiş ya da değişmiş.
                Err(e) if matches!(e.kind(), io::ErrorKind::NotFound | io::ErrorKind::InvalidInput) => {
                    return Ok(Yoklama { yeni_kayit: vardi, ..Default::default() });
                }
                Err(e) => return Err(e),
            };
            self.acik = Some((aday.yol.clone(), o, Yazan::default()));
        }
        let Some((yol, okuyucu, yazan)) = &mut self.acik else { return Ok(Yoklama::default()) };
        let p = okuyucu.oku(&self.sinir)?;
        let durum = if ozet_var(yol) {
            Durum::Bitti
        } else {
            yazan.durum(okuyucu, aday.sira.0, aday.sessiz, &self.sinir)
        };
        Ok(Yoklama {
            durum,
            oyun: oyun_adi(yol),
            dosya: Some(yol.clone()),
            yeni_kayit: !ayni || p.bastan,
            ornekler: p.ornekler,
            baslangic_ms: okuyucu.baslangic_ms,
            devami_var: p.devami_var,
            sinir_asildi: okuyucu.sinir_asildi,
        })
    }

    fn en_yeni(&self, simdi: SystemTime) -> io::Result<Option<Aday>> {
        let mut en_iyi: Option<Aday> = None;
        for girdi in fs::read_dir(&self.klasor)?.flatten() {
            let ad = girdi.file_name();
            let Some((_, damga)) = ad_coz(&ad) else { continue };
            // `DirEntry::metadata` bağı izlemez.
            let Ok(bilgi) = girdi.metadata() else { continue };
            let Ok(yazilma) = bilgi.modified() else { continue };
            if !bilgi.is_file() {
                continue;
            }
            // Saat geri alındıysa gelecekte görünen dosya yazılıyor sayılmaz.
            let fark = simdi.duration_since(yazilma).or_else(|e| {
                let ileri = e.duration();
                if ileri <= self.sinir.durgun { Ok(ileri) } else { Err(e) }
            });
            let sessiz = fark.unwrap_or(Duration::MAX);
            let yaziliyor = sessiz <= self.sinir.durgun;
            let sira = (yaziliyor, if yaziliyor { damga.to_vec() } else { Vec::new() }, yazilma);
            if en_iyi.as_ref().is_none_or(|e| sira > e.sira) {
                en_iyi = Some(Aday { yol: girdi.path(), bilgi, sira, sessiz });
            }
        }
        Ok(en_iyi)
    }
}

/// Dosyayı yazmak için açık tutan süreç. Yalnız okuyanlar (bu program) sayılmaz; okunamayan süreç atlanır.
fn yazan_bul(kayit: (u64, u64)) -> Option<PathBuf> {
    fs::read_dir("/proc")
        .ok()?
        .flatten()
        .filter(|s| s.file_name().as_bytes().first().is_some_and(u8::is_ascii_digit))
        .filter_map(|s| fs::read_dir(s.path().join("fd")).ok())
        .flat_map(|fdler| fdler.flatten())
        .map(|fd| fd.path())
        .find(|y| yaziyor(y, kayit))
}

fn yaziyor(fd: &Path, kayit: (u64, u64)) -> bool {
    // Önce adın sonuna bakılır: her sürecin her dosyasına `stat` gitmesin.
    if !fs::read_link(fd).is_ok_and(|h| h.as_os_str().as_bytes().ends_with(b".csv")) {
        return false;
    }
    let yazma_icin = || {
        let (Some(no), Some(surec)) = (fd.file_name(), fd.parent().and_then(Path::parent)) else { return false };
        let bilgi = fs::read_to_string(surec.join("fdinfo").join(no)).unwrap_or_default();
        let bayrak = bilgi.lines().find_map(|s| u32::from_str_radix(s.strip_prefix("flags:")?.trim(), 8).ok());
        // Son iki bit: 0 yalnız okuma, 1 yazma, 2 ikisi.
        bayrak.is_some_and(|b| b & 3 != 0)
    };
    fs::metadata(fd).is_ok_and(|m| kimlik(&m) == kayit) && yazma_icin()
}

fn ozet_var(kayit: &Path) -> bool {
    let Some(govde) = kayit.file_stem() else { return false };
    let mut ad = govde.to_owned();
    ad.push("_summary.csv");
    fs::symlink_metadata(kayit.with_file_name(ad)).is_ok_and(|m| m.is_file())
}

#[cfg(test)]
mod testler {
    use super::*;
    use crate::deneme::*;

    const A: &str = "oyun_2026-01-02_10-00-00.csv";
    const B: &str = "baska oyun.exe_2026-01-02_11-00-00.csv";

    fn izle(k: &GeciciKlasor) -> Izleyici {
        Izleyici::yeni(k.yol(), Sinir::default())
    }

    fn zaman_ver(yol: &Path, t: SystemTime) {
        File::options().write(true).open(yol).unwrap().set_modified(t).unwrap();
    }

    #[test]
    fn adlar() {
        let ad = |s: &str| oyun_adi(Path::new(s));
        assert_eq!(ad(B).as_deref(), Some("baska oyun.exe"));
        assert_eq!(ad("a_b_2026-01-02_10-00-00.csv").as_deref(), Some("a_b"));
        for yanlis in ["oyun_2026-01-02_10-00-00_summary.csv", "_2026-01-02_10-00-00.csv", "2026-01-02_10-00-00.csv", "a.csv", ".csv", "oyun_2026-01-02_10-00-0x.csv", "oyun_2026-01-02_10-00-00.txt"] {
            assert_eq!(ad(yanlis), None, "{yanlis}");
        }
    }

    #[test]
    fn eklenenler_artimli_okunur() {
        let k = GeciciKlasor::yeni();
        let mut i = izle(&k);
        assert_eq!(i.yokla().unwrap(), Yoklama::default());

        k.yaz(A, &kayit(Surum::V069, &[10.0, 10.0]));
        let y = i.yokla().unwrap();
        assert_eq!((y.durum, y.yeni_kayit, y.ornekler.len()), (Durum::Yaziliyor, true, 2));
        assert_eq!(y.oyun.as_deref(), Some("oyun"));

        let y = i.yokla().unwrap();
        assert!(y.ornekler.is_empty() && !y.yeni_kayit);

        // Yarım satır tamamlanınca bir kez okunur.
        let s = satir(Surum::V069, 20_000_000, 12.0);
        k.ekle(A, &s[..15]);
        assert!(i.yokla().unwrap().ornekler.is_empty());
        k.ekle(A, &s[15..]);
        let y = i.yokla().unwrap();
        assert_eq!(y.ornekler, [Ornek { gecen_ns: 32_000_000, kare_ms: 12.0 }]);
        assert!(!y.yeni_kayit);
    }

    #[test]
    fn kesilen_yenilenen_ve_silinen_dosya() {
        let k = GeciciKlasor::yeni();
        let yol = k.yaz(A, &kayit(Surum::V081, &[10.0; 5]));
        let mut i = izle(&k);
        assert_eq!(i.yokla().unwrap().ornekler.len(), 5);

        k.yaz(A, &kayit(Surum::V081, &[10.0; 2]));
        let y = i.yokla().unwrap();
        assert_eq!((y.yeni_kayit, y.ornekler.len()), (true, 2));

        // Aynı ad, başka dosya.
        let gecici = k.yaz("gecici", &kayit(Surum::V081, &[10.0; 9]));
        fs::rename(gecici, &yol).unwrap();
        let y = i.yokla().unwrap();
        assert_eq!((y.yeni_kayit, y.ornekler.len()), (true, 9));

        fs::remove_file(&yol).unwrap();
        let y = i.yokla().unwrap();
        assert_eq!((y.durum, y.yeni_kayit, y.dosya), (Durum::KayitYok, true, None));
        assert!(!i.yokla().unwrap().yeni_kayit);

        drop(k);
        assert!(i.yokla().is_err());
    }

    #[test]
    fn yazilan_kayitlarin_en_son_baslayani_secilir() {
        let k = GeciciKlasor::yeni();
        let simdi = SystemTime::now();
        let eski = k.yaz(A, &kayit(Surum::V069, &[10.0]));
        let yeni = k.yaz(B, &kayit(Surum::V069, &[10.0, 10.0]));
        let mut i = izle(&k);
        // Önce açılan başlatıcı daha son yazmış olsa da oyun seçilir.
        zaman_ver(&eski, simdi);
        zaman_ver(&yeni, simdi - Duration::from_secs(1));
        assert_eq!(i.yokla_an(simdi).unwrap().dosya.as_ref(), Some(&yeni));
        // Oyun kapandı, öbürü hâlâ yazıyor.
        zaman_ver(&yeni, simdi - Duration::from_secs(60));
        let y = i.yokla_an(simdi).unwrap();
        assert_eq!((y.dosya.as_ref(), y.yeni_kayit), (Some(&eski), true));
        // Hiçbiri yazılmıyor: son yazılan kalır.
        for (sn, durum) in [(30, Durum::Durgun), (61, Durum::Bitti)] {
            let y = i.yokla_an(simdi + Duration::from_secs(sn)).unwrap();
            assert_eq!((y.dosya.as_ref(), y.durum), (Some(&eski), durum), "{sn}");
        }
    }

    /// Kaydı MangoHud gibi ekleme kipinde açık tutan süreç.
    fn yazan_surec(yol: &Path) -> std::process::Child {
        let mut c = std::process::Command::new("/bin/sh")
            .args(["-c", r#"exec 3>>"$1"; echo hazir; read x"#, "sh"])
            .arg(yol)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        c.stdout.as_mut().unwrap().read_exact(&mut [0; 6]).unwrap();
        c
    }

    #[test]
    fn oyun_ozet_yazmadan_kapaninca_biter_duraklayinca_bitmez() {
        let k = GeciciKlasor::yeni();
        let yol = k.yaz(A, &kayit(Surum::V081, &[10.0; 3]));
        let mut oyun = yazan_surec(&yol);
        let simdi = SystemTime::now();
        let sn = Duration::from_secs;
        let mut i = izle(&k);
        assert_eq!(i.yokla_an(simdi).unwrap().durum, Durum::Yaziliyor);
        // Oyun yaşıyor: uzun duraklama bitiş değil.
        for s in [10, 300] {
            assert_eq!(i.yokla_an(simdi + sn(s)).unwrap().durum, Durum::Durgun, "{s}");
        }
        // Süreç sonsuza dek açık tutsa da bir yerde biter.
        assert_eq!(i.yokla_an(simdi + sn(700)).unwrap().durum, Durum::Bitti);

        // Oyun geri dönüp yazarsa kayıt sürer, sonra çökerse bekletmeden biter.
        k.ekle(A, &satir(Surum::V081, 30_000_000, 10.0));
        assert_eq!(i.yokla_an(simdi).unwrap().durum, Durum::Yaziliyor);
        assert_eq!(i.yokla_an(simdi + sn(10)).unwrap().durum, Durum::Durgun);
        oyun.kill().unwrap();
        oyun.wait().unwrap();
        assert_eq!(i.yokla_an(simdi + sn(10)).unwrap().durum, Durum::Bitti);
    }

    #[test]
    fn yalniz_okuyan_surec_yazan_sayilmaz() {
        let k = GeciciKlasor::yeni();
        let yol = k.yaz(A, &kayit(Surum::V069, &[10.0]));
        let _okuyan = File::open(&yol).unwrap();
        let kim = kimlik(&fs::metadata(&yol).unwrap());
        assert_eq!(yazan_bul(kim), None);
        let _yazan = File::options().append(true).open(&yol).unwrap();
        assert!(yazan_bul(kim).is_some());
    }

    #[test]
    fn ozet_yazilinca_biter() {
        let k = GeciciKlasor::yeni();
        k.yaz(A, &kayit(Surum::V069, &[10.0]));
        k.yaz("oyun_2026-01-02_10-00-00_summary.csv", OZET);
        let y = izle(&k).yokla().unwrap();
        assert_eq!((y.durum, y.ornekler.len()), (Durum::Bitti, 1));
    }

    #[test]
    fn bag_ve_alt_klasor_izlenmez() {
        let k = GeciciKlasor::yeni();
        let disari = GeciciKlasor::yeni();
        let hedef = disari.yaz(A, &kayit(Surum::V069, &[10.0]));
        let bag = k.yol().join(A);
        std::os::unix::fs::symlink(&hedef, &bag).unwrap();
        fs::create_dir(k.yol().join(B)).unwrap();
        fs::create_dir(k.yol().join("alt")).unwrap();
        k.yaz(&format!("alt/{A}"), &kayit(Surum::V069, &[10.0]));
        assert_eq!(izle(&k).yokla().unwrap().durum, Durum::KayitYok);
        assert!(kayit_oku(&bag, &Sinir::default()).is_err());
        // Listelemeden sonra bağa dönüşen yol: kimlik tutmaz.
        let baska = k.yaz("baska", "");
        assert!(Okuyucu::ac(&bag, &fs::symlink_metadata(baska).unwrap()).is_err());
    }

    #[test]
    fn sinirlar() {
        let k = GeciciKlasor::yeni();
        let metin = kayit(Surum::V072, &[10.0; 100]);
        let yol = k.yaz(A, &metin);

        let mut i = Izleyici::yeni(k.yol(), Sinir { yoklama_basina: 100, ..Default::default() });
        let (mut adet, mut tur) = (0, 0);
        loop {
            let y = i.yokla().unwrap();
            assert!(y.baslangic_ms.is_none() || !y.devami_var);
            adet += y.ornekler.len();
            tur += 1;
            if !y.devami_var {
                break;
            }
        }
        assert_eq!((adet, tur), (100, metin.len().div_ceil(100)));

        let az = kayit_oku(&yol, &Sinir { en_cok_ornek: 7, ..Default::default() }).unwrap();
        assert_eq!((az.ornekler.len(), az.sinir_asildi), (7, true));
        let kisa = kayit_oku(&yol, &Sinir { en_buyuk_dosya: 1000, ..Default::default() }).unwrap();
        assert!(kisa.sinir_asildi && kisa.ornekler.len() < 20 && kisa.baslangic_ms.is_none());
        let tam = kayit_oku(&yol, &Sinir { en_buyuk_dosya: metin.len() as u64, ..Default::default() }).unwrap();
        assert_eq!((tam.ornekler.len(), tam.sinir_asildi), (100, false));
    }

    #[test]
    fn sinir_bilgisi_sonraki_parcada_kaybolmaz() {
        let k = GeciciKlasor::yeni();
        let sinir = Sinir { en_cok_ornek: 2, yoklama_basina: 50, ..Default::default() };
        let yol = k.yaz(A, &format!("{}{}", kayit(Surum::V069, &[10.0; 5]), "bozuk\n".repeat(50)));
        let o = kayit_oku(&yol, &sinir).unwrap();
        assert_eq!((o.ornekler.len(), o.sinir_asildi), (2, true));

        let mut i = Izleyici::yeni(k.yol(), sinir);
        while i.yokla().unwrap().devami_var {}
        assert!(i.yokla().unwrap().sinir_asildi);
        // Yeni kayıt ve kesilmiş dosya sıfırdan başlar.
        k.ekle(A, &kayit(Surum::V069, &[10.0]));
        while i.yokla().unwrap().devami_var {}
        assert!(!i.yokla().unwrap().sinir_asildi);
        k.ekle(A, &kayit(Surum::V069, &[10.0; 5]));
        while i.yokla().unwrap().devami_var {}
        assert!(i.yokla().unwrap().sinir_asildi);
        k.yaz(A, &kayit(Surum::V069, &[10.0]));
        while i.yokla().unwrap().devami_var {}
        assert!(!i.yokla().unwrap().sinir_asildi);
    }

    #[test]
    fn ikinci_baslikta_eski_baslangic_kalmaz() {
        let k = GeciciKlasor::yeni();
        k.yaz(A, &kayit(Surum::V069, &[10.0]));
        let mut i = izle(&k);
        assert!(i.yokla().unwrap().baslangic_ms.is_some());
        k.ekle(A, &basliklar(Surum::V069));
        let y = i.yokla().unwrap();
        assert_eq!((y.yeni_kayit, y.baslangic_ms), (true, None));
    }

    #[test]
    fn uzun_satir_atlanir() {
        let k = GeciciKlasor::yeni();
        let metin = format!("{}{}\n{}", basliklar(Surum::V069), "9".repeat(3 * EN_BUYUK_SATIR), satir(Surum::V069, 0, 10.0));
        let yol = k.yaz(A, &metin);
        for yoklama_basina in [1000, 1 << 20] {
            let o = kayit_oku(&yol, &Sinir { yoklama_basina, ..Default::default() }).unwrap();
            assert_eq!(o.ornekler.len(), 1);
        }
    }

    #[test]
    fn baslangic_son_yazmadan_bulunur() {
        let k = GeciciKlasor::yeni();
        let yol = k.yaz(A, &kayit(Surum::V069, &[1000.0, 500.0]));
        zaman_ver(&yol, UNIX_EPOCH + Duration::from_millis(1_800_000_001_500));
        assert_eq!(kayit_oku(&yol, &Sinir::default()).unwrap().baslangic_ms, Some(1_800_000_000_000));
        // Sonu yarım satır: son yazma anı bilinen örneğe ait değil.
        k.ekle(A, "12,3");
        assert_eq!(kayit_oku(&yol, &Sinir::default()).unwrap().baslangic_ms, None);
    }

    #[test]
    fn dosyaya_eklenen_ikinci_kayit_oncekini_siler() {
        let k = GeciciKlasor::yeni();
        k.yaz(A, &kayit(Surum::V069, &[10.0; 3]));
        let mut i = izle(&k);
        i.yokla().unwrap();
        k.ekle(A, &kayit(Surum::V069, &[20.0]));
        let y = i.yokla().unwrap();
        assert_eq!((y.yeni_kayit, y.ornekler.len()), (true, 1));
    }
}
