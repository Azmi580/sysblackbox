//! Süreçlerin ekran kartı kullanımı: `/proc/PID/fdinfo` (çekirdek belgesi: gpu/drm-usage-stats).
//!
//! Root istemez, ama yalnız bu kullanıcının süreçleri okunabilir; toplam bu yüzden eksik olabilir.
//! Kullanım iki okuma arasındaki farktır. Kart, açık dosyanın hedefinden (`/dev/dri/...`) bilinir;
//! uyuyan kartın dosyası hiç açılmaz.

use super::kart::klasor;
use ortak::islem::proc::sinirli_metin_oku;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Instant;

const EN_BUYUK_FDINFO: usize = 16 * 1024;
/// Bir sürecin açık dosyaları ilk görüldüğü bu kadar aramada gezilir: program kartı açılışta kullanmaya başlar.
const YENI_SUREC_ARAMASI: u8 = 2;
/// Kartı sonradan açan süreç için bütün süreçler bu kadar aramada bir gezilir. Asıl masraf bu gezmedir.
const TAM_GEZME: u32 = 6;

/// Kartın bu kullanıcıya ait kullanımı; oranlar yüzde.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct KartKullanimi {
    /// Motor adı -> doluluk. Karşılaştıracak önceki okuma yoksa boş.
    pub motorlar: HashMap<String, f64>,
    /// Aynı sürecin bütün bağlantıları toplanmıştır.
    pub surecler: Vec<Surec>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Surec {
    pub pid: u32,
    motorlar: HashMap<String, f64>,
    pub vram: Option<u64>,
    pub paylasimli: Option<u64>,
}

/// En dolu motor; motorlar ayrı donanım olduğu için toplanmaz.
fn en_dolu(motorlar: &HashMap<String, f64>) -> Option<u32> {
    motorlar.values().copied().reduce(f64::max).map(yuvarla)
}

fn yuvarla(y: f64) -> u32 {
    y.clamp(0.0, 100.0).round() as u32
}

impl KartKullanimi {
    pub fn yuzde(&self) -> Option<u32> {
        en_dolu(&self.motorlar)
    }

    pub fn motor(&self, adlar: &[&str]) -> Option<u32> {
        adlar.iter().filter_map(|a| self.motorlar.get(*a)).copied().reduce(f64::max).map(yuvarla)
    }

    /// Süreçlerin paylaştığı tampon her birinde sayılır.
    pub fn paylasimli(&self) -> Option<u64> {
        self.surecler.iter().filter_map(|s| s.paylasimli).reduce(u64::saturating_add)
    }
}

impl Surec {
    pub fn yuzde(&self) -> Option<u32> {
        en_dolu(&self.motorlar)
    }
}

/// Açık bir ekran kartı dosyası.
#[derive(Debug, Clone)]
struct Acik {
    pid: u32,
    fdinfo: PathBuf,
    dugum: String,
}

struct Onceki {
    an: Instant,
    motorlar: HashMap<String, Sayac>,
}

pub struct FdOkuyucu {
    proc: PathBuf,
    /// Son tam taramada bulunanlar, istemci başına bir tane.
    bilinen: Vec<Acik>,
    /// (PCI adresi, istemci) -> sayaçlar.
    onceki: HashMap<(String, u64), Onceki>,
    /// PID -> dosyaları kaç aramada gezildi.
    gezilen: HashMap<u32, u8>,
    arama: u32,
    /// Son aramada bakılan kartlar; yenisi eklenirse (kart uyandı, pencere açıldı) herkes yeniden gezilir.
    aranan: HashSet<String>,
}

impl FdOkuyucu {
    pub fn yeni(kok: &Path) -> Self {
        FdOkuyucu { proc: kok.join("proc"), bilinen: Vec::new(), onceki: HashMap::new(), gezilen: HashMap::new(), arama: 0, aranan: HashSet::new() }
    }

    /// `dugumler`: okunacak kartların `/dev/dri` adı -> PCI adresi. `ara` değilse yalnız bilinen dosyalara
    /// bakılır; süreç listesi gezilmez.
    pub fn oku(&mut self, dugumler: &HashMap<String, String>, ara: bool, simdi: Instant) -> HashMap<String, KartKullanimi> {
        let adaylar = if ara { self.ara(dugumler) } else { std::mem::take(&mut self.bilinen) };
        let mut kartlar: HashMap<String, KartKullanimi> = HashMap::new();
        let mut gorulen: HashSet<(String, u64)> = HashSet::new();
        let mut yeni_onceki = HashMap::new();
        for a in adaylar {
            let Some(pci) = dugumler.get(&a.dugum) else { continue };
            // Süreç bitmiş ya da dosya kapanmış olabilir.
            let Some(i) = sinirli_metin_oku(&a.fdinfo, EN_BUYUK_FDINFO).ok().and_then(|m| Istemci::ayristir(&m)) else {
                continue;
            };
            let anahtar = (pci.clone(), i.no);
            // Aynı istemci birden çok dosyada ve süreçte görünür.
            if !gorulen.insert(anahtar.clone()) {
                continue;
            }
            let onceki = self.onceki.remove(&anahtar);
            let kart = kartlar.entry(pci.clone()).or_default();
            let yer = kart.surecler.iter().position(|s| s.pid == a.pid).unwrap_or_else(|| {
                kart.surecler.push(Surec { pid: a.pid, ..Default::default() });
                kart.surecler.len() - 1
            });
            let surec = &mut kart.surecler[yer];
            let mut motorlar = HashMap::new();
            for (ad, m) in i.motorlar {
                let mut sayac = m.sayac;
                if let Some((o, eski)) = onceki.as_ref().and_then(|o| Some((o, o.motorlar.get(&ad)?))) {
                    let y = sayac.doluluk(eski, simdi.saturating_duration_since(o.an).as_nanos() as f64)
                        / f64::from(m.kapasite.max(1));
                    *kart.motorlar.entry(ad.clone()).or_default() += y;
                    *surec.motorlar.entry(ad.clone()).or_default() += y;
                }
                motorlar.insert(ad, sayac);
            }
            for (hedef, deger) in [(&mut surec.vram, i.vram), (&mut surec.paylasimli, i.paylasimli)] {
                *hedef = hedef.iter().copied().chain(deger).reduce(u64::saturating_add);
            }
            yeni_onceki.insert(anahtar, Onceki { an: simdi, motorlar });
            self.bilinen.push(a);
        }
        self.onceki = yeni_onceki;
        kartlar
    }

    /// Başka kullanıcının `fd` klasörü açılamaz, atlanır.
    fn ara(&mut self, dugumler: &HashMap<String, String>) -> Vec<Acik> {
        if self.arama % TAM_GEZME == 0 || dugumler.keys().any(|d| !self.aranan.contains(d)) {
            self.gezilen.clear();
            self.arama = 0;
        }
        self.arama += 1;
        self.aranan = dugumler.keys().cloned().collect();
        let mut bulunan = std::mem::take(&mut self.bilinen);
        let mut gezilen = HashMap::new();
        for surec in klasor(&self.proc) {
            let Some(pid) = surec.file_name().to_str().and_then(|a| a.parse().ok()) else { continue };
            let sayi = self.gezilen.get(&pid).copied().unwrap_or(0);
            gezilen.insert(pid, sayi.saturating_add(1));
            if sayi >= YENI_SUREC_ARAMASI {
                continue;
            }
            bulunan.retain(|a: &Acik| a.pid != pid);
            let yol = surec.path();
            for fd in klasor(&yol.join("fd")) {
                let Ok(hedef) = std::fs::read_link(fd.path()) else { continue };
                let Some(dugum) = hedef.to_str().and_then(|h| h.strip_prefix("/dev/dri/")) else { continue };
                if dugumler.contains_key(dugum) {
                    let fdinfo = yol.join("fdinfo").join(fd.file_name());
                    bulunan.push(Acik { pid, fdinfo, dugum: dugum.to_owned() });
                }
            }
        }
        self.gezilen = gezilen;
        bulunan
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Sayac {
    mesgul_ns: Option<u64>,
    /// xe: (meşgul, toplam) çevrim.
    cevrim: Option<u64>,
    toplam_cevrim: Option<u64>,
}

impl Sayac {
    /// Yüzde. Sayaç geçici olarak geri gidebilir; belge, eskisi aşılana kadar büyük değerde kalınmasını ister.
    fn doluluk(&mut self, eski: &Sayac, gecen_ns: f64) -> f64 {
        let ilerle = |yeni: &mut Option<u64>, eski: Option<u64>| {
            let (y, e) = ((*yeni)?, eski?);
            *yeni = Some(y.max(e));
            Some(y.saturating_sub(e) as f64)
        };
        let cevrim = ilerle(&mut self.cevrim, eski.cevrim);
        let toplam = ilerle(&mut self.toplam_cevrim, eski.toplam_cevrim);
        let ns = ilerle(&mut self.mesgul_ns, eski.mesgul_ns);
        let (pay, payda) = match (cevrim, toplam, ns) {
            (Some(c), Some(t), _) => (c, t),
            (_, _, Some(n)) => (n, gecen_ns),
            _ => return 0.0,
        };
        if payda > 0.0 { (pay * 100.0 / payda).min(100.0) } else { 0.0 }
    }
}

#[derive(Debug, Default, PartialEq)]
struct Motor {
    sayac: Sayac,
    /// Aynı işi yapan motor sayısı; yazılmamışsa 0.
    kapasite: u32,
}

#[derive(Debug, Default, PartialEq)]
struct Istemci {
    no: u64,
    motorlar: HashMap<String, Motor>,
    vram: Option<u64>,
    paylasimli: Option<u64>,
}

impl Istemci {
    /// Numarası olmayan istemci sayılmaz: çift saymayı önlemenin yolu yoktur.
    fn ayristir(metin: &str) -> Option<Self> {
        let mut i = Istemci::default();
        let mut no = None;
        // Bölge -> (resident, memory, total); ilk bulunan kullanılır.
        let mut bolgeler: HashMap<&str, [Option<u64>; 3]> = HashMap::new();
        for (ad, deger) in metin.lines().filter_map(|s| s.strip_prefix("drm-")?.split_once(':')) {
            let mut parca = deger.split_whitespace();
            let Some(sayi) = parca.next().and_then(|d| d.parse::<u64>().ok()) else { continue };
            let birim = parca.next();
            let mut motor = |ad: &str, yaz: fn(&mut Motor, u64)| yaz(i.motorlar.entry(ad.to_owned()).or_default(), sayi);
            let mut bolge = |ad, sira: usize| {
                let kat = match birim {
                    None => 1,
                    Some("KiB") => 1 << 10,
                    Some("MiB") => 1 << 20,
                    Some(_) => return,
                };
                bolgeler.entry(ad).or_default()[sira] = Some(sayi.saturating_mul(kat));
            };
            if ad == "client-id" {
                no = Some(sayi);
            } else if let Some(m) = ad.strip_prefix("engine-capacity-") {
                motor(m, |m, s| m.kapasite = u32::try_from(s).unwrap_or(1));
            } else if let Some(m) = ad.strip_prefix("engine-") {
                if birim == Some("ns") {
                    motor(m, |m, s| m.sayac.mesgul_ns = Some(s));
                }
            } else if let Some(m) = ad.strip_prefix("total-cycles-") {
                motor(m, |m, s| m.sayac.toplam_cevrim = Some(s));
            } else if let Some(m) = ad.strip_prefix("cycles-") {
                motor(m, |m, s| m.sayac.cevrim = Some(s));
            } else if let Some(b) = ad.strip_prefix("resident-") {
                bolge(b, 0);
            } else if let Some(b) = ad.strip_prefix("memory-") {
                bolge(b, 1);
            } else if let Some(b) = ad.strip_prefix("total-") {
                bolge(b, 2);
            }
        }
        for (ad, d) in bolgeler {
            let hedef = match ad.trim_end_matches(|c: char| c.is_ascii_digit()) {
                "vram" | "local" => &mut i.vram,
                "system" | "gtt" | "cpu" | "memory" => &mut i.paylasimli,
                _ => continue,
            };
            *hedef = hedef.iter().copied().chain(d.into_iter().flatten().next()).reduce(u64::saturating_add);
        }
        i.no = no?;
        // Kapasite satırı olup sayacı olmayan motor ölçülmez.
        i.motorlar.retain(|_, m| m.sayac != Sayac::default());
        Some(i)
    }
}
