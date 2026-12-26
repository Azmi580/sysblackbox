//! Köprünün satırları. Alanların açıklaması `ros/SOZLESME.md`, ROS 1 farkları `ros1/FARKLAR.md`.
//!
//! Bilinmeyen alan atlanır; eksik ya da `null` alan varsayılan değerini alır. Bilinmeyen `tur` ve bilinmeyen
//! durum adı hata değildir. ROS 1'in ek alanları (`roscore`, `sim_saati`) ROS 2'de `None` kalır.

use serde::Deserialize;
use serde_json::Value;

/// Bu istemcinin anladığı sözleşme.
pub const SOZLESME: u32 = 1;
/// Satır sonu dahil.
pub const EN_BUYUK_SATIR: usize = 256 * 1024;
/// Köprünün kabul ettiği en çok izlenen topic; ayarıyla azaltılmış olabilir.
pub const EN_COK_IZLENEN: usize = 8;
const EN_UZUN_AD: usize = 256;

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "tur", rename_all = "snake_case")]
pub enum Satir {
    Surum(SurumSatiri),
    Hazir(RosBilgisi),
    Hata(HataSatiri),
    Dugumler(DugumParcasi),
    Kayboldu(Kaybolan),
    Topicler(TopicParcasi),
    Olcum(OlcumSatiri),
    Durum(KopruYuku),
    Cevap(Cevap),
    /// Daha yeni köprüden gelen satır; atlanır.
    #[serde(other)]
    Taninmayan,
}

impl Satir {
    pub fn coz(satir: &[u8]) -> serde_json::Result<Self> {
        let mut v: Value = serde_json::from_slice(satir)?;
        bosluklari_at(&mut v);
        serde_json::from_value(v)
    }
}

/// `null` ile eksik alan aynı anlama gelir; alan alan ele almak yerine baştan çıkarılır.
fn bosluklari_at(v: &mut Value) {
    match v {
        Value::Object(o) => {
            o.retain(|_, d| !d.is_null());
            o.values_mut().for_each(bosluklari_at);
        }
        Value::Array(l) => {
            l.retain(|d| !d.is_null());
            l.iter_mut().for_each(bosluklari_at);
        }
        _ => {}
    }
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct SurumSatiri {
    pub sozlesme: u32,
    pub kopru: String,
}

/// `hazir` satırı.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct RosBilgisi {
    /// Dağıtım adı, ör. `humble`.
    pub ros: String,
    /// ROS 1'de yok.
    pub rmw: Option<String>,
    /// ROS 1'de yok.
    pub domain: Option<u32>,
    pub yalniz_yerel: Option<bool>,
}

impl RosBilgisi {
    /// Noetic, ROS 1'in son sürümüdür; köprü daha eskisini desteklemez.
    pub fn ros1_mi(&self) -> bool {
        self.ros == "noetic"
    }
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct HataSatiri {
    pub kod: HataKodu,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HataKodu {
    RosYok,
    RosBaslamadi,
    #[default]
    #[serde(other)]
    Bilinmiyor,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct DugumParcasi {
    pub zaman_ms: u64,
    pub tur_no: u64,
    pub alinmayan: u64,
    pub parca: u32,
    pub parca_sayisi: u32,
    pub dugumler: Vec<Dugum>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct TopicParcasi {
    pub zaman_ms: u64,
    pub tur_no: u64,
    pub alinmayan: u64,
    pub parca: u32,
    pub parca_sayisi: u32,
    pub topicler: Vec<Topic>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Dugum {
    pub ad: String,
    pub uzay: String,
    pub gizli: bool,
    /// Köprünün kendi node'u.
    pub kendi: bool,
    pub durum: DugumDurumu,
    pub gorunme_ms: Option<u64>,
    /// Kaybolduysa son görülme zamanı.
    pub kaybolma_ms: Option<u64>,
    pub geri_gelme: u32,
    /// 1'den büyükse ad çakışması var.
    pub ayni_adli: u32,
    pub yayinlar: Vec<String>,
    pub abonelikler: Vec<String>,
    pub servisler: Vec<String>,
    pub kirpilan: u32,
    pub pid: Option<u32>,
    /// PID başka programa geçmiş olabilir: kullanmadan önce `/proc/PID/stat` ile karşılaştırılmalı.
    pub surec_baslangic: Option<u64>,
    pub kesinlik: Kesinlik,
    pub kanit: Vec<Kanit>,
    pub aday_pidler: Vec<u32>,
    pub surec: Option<SurecDurumu>,
    /// 1'den büyükse CPU ve RAM ortaktır.
    pub surecteki_node: Option<u32>,
    pub makine: Option<Makine>,
    pub sim_saati: Option<bool>,
}

impl Dugum {
    /// `/robot/lidar`
    pub fn tam_ad(&self) -> String {
        format!("{}/{}", self.uzay.trim_end_matches('/'), self.ad)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DugumDurumu {
    Var,
    /// Son turda görünmedi, henüz kayıp sayılmaz.
    Bekliyor,
    Kayboldu,
    #[default]
    #[serde(other)]
    Bilinmiyor,
}

/// Node ile süreç eşleşmesinin güveni.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kesinlik {
    Kesin,
    /// Ekranda "olası" yazılmalı.
    Olasi,
    #[default]
    #[serde(other)]
    Bilinmiyor,
}

/// `Xmlrpc` ve `Port` yalnız ROS 1'de, `Kimlik`, `Arguman`, `AyniKatilimci` ve `Ad` yalnız ROS 2'de.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kanit {
    Kimlik,
    Arguman,
    AyniKatilimci,
    Ad,
    Kendi,
    Xmlrpc,
    Port,
    #[serde(other)]
    Bilinmiyor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SurecDurumu {
    Calisiyor,
    Bitti,
    #[serde(other)]
    Bilinmiyor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Makine {
    Bu,
    Baska,
    #[serde(other)]
    Bilinmiyor,
}

/// `kayboldu` satırı.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Kaybolan {
    /// Tam ad.
    pub dugum: String,
    /// Son görülme zamanı.
    pub zaman_ms: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Topic {
    pub ad: String,
    pub gizli: bool,
    /// ROS 2'de `sensor_msgs/msg/LaserScan`, ROS 1'de `sensor_msgs/LaserScan`.
    pub tipler: Vec<String>,
    pub yayinci_sayisi: u32,
    pub abone_sayisi: u32,
    /// ROS 1'de QoS yoktur, boş kalır.
    pub yayin_qos: Vec<Qos>,
    pub abone_qos: Vec<Qos>,
    pub qos_uyumsuz: bool,
    pub izleniyor: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Qos {
    pub guvenilirlik: Option<String>,
    pub kalicilik: Option<String>,
    pub gecmis: Option<String>,
    pub derinlik: Option<u64>,
    pub deadline_ms: Option<f64>,
    pub canlilik: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct OlcumSatiri {
    pub zaman_ms: u64,
    pub pencere_ms: u64,
    pub topicler: Vec<TopicOlcumu>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct TopicOlcumu {
    pub topic: String,
    pub tip: Option<String>,
    pub durum: OlcumDurumu,
    pub birden_cok_tip: bool,
    pub hz: Option<f64>,
    pub sapma_ms: Option<f64>,
    pub en_uzun_bosluk_ms: Option<f64>,
    pub sessizlik_ms: Option<f64>,
    pub bayt_sn: Option<f64>,
    pub yas_ms: Option<f64>,
    pub yas_en_cok_ms: Option<f64>,
    pub yas_durumu: Option<YasDurumu>,
    pub mesaj_sayisi: u64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OlcumDurumu {
    Olculuyor,
    MesajYok,
    Bekliyor,
    YayinciYok,
    TurBulunamadi,
    QosUyumsuz,
    AboneOlunamadi,
    #[default]
    #[serde(other)]
    Bilinmiyor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum YasDurumu {
    Tamam,
    BaslikYok,
    DamgaBos,
    SaatUyumsuz,
    SimSaati,
    #[serde(other)]
    Bilinmiyor,
}

/// `durum` satırı: köprünün kendi yükü ve ağın özeti.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct KopruYuku {
    pub zaman_ms: u64,
    /// Tek çekirdek = 100.
    pub cpu_yuzde: f64,
    pub rss_bayt: u64,
    pub kesif_ms: Option<f64>,
    pub dugum_sayisi: u32,
    pub topic_sayisi: u32,
    pub izlenen_sayisi: u32,
    /// 0'dan büyükse ağda simülasyon saati var.
    pub clock_yayinci: u32,
    /// Yalnız ROS 1: roscore cevap veriyor mu.
    pub roscore: Option<bool>,
    /// Yalnız ROS 1: genel `/use_sim_time`.
    pub sim_saati: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Cevap {
    pub komut: Option<String>,
    pub topic: Option<String>,
    pub sonuc: String,
    pub neden: Option<RedNedeni>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RedNedeni {
    BozukJson,
    SatirCokUzun,
    BilinmeyenKomut,
    GecersizTopic,
    SinirDolu,
    Izlenmiyor,
    #[serde(other)]
    Bilinmiyor,
}

/// Köprünün kuralı: `/` ile başlayan parçalar; harf, rakam ve `_`; parça rakamla başlamaz.
pub fn topic_gecerli(ad: &str) -> bool {
    let parca = |p: &str| {
        !p.is_empty()
            && !p.starts_with(|c: char| c.is_ascii_digit())
            && p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    };
    ad.len() <= EN_UZUN_AD && ad.strip_prefix('/').is_some_and(|a| a.split('/').all(parca))
}

/// `topic` geçerli olmalı; o zaman kaçış gerektiren karakter içermez.
pub(crate) fn komut_satiri(komut: &str, topic: &str) -> String {
    debug_assert!(topic_gecerli(topic));
    format!("{{\"komut\":\"{komut}\",\"topic\":\"{topic}\"}}\n")
}

#[cfg(test)]
mod testler {
    use super::*;

    fn coz(s: &str) -> Satir {
        Satir::coz(s.as_bytes()).unwrap()
    }

    /// Belgedeki örneklerin hepsi okunmalı; sözleşme değişirse ilk burası söyler.
    #[test]
    fn sozlesme_belgesindeki_ornekler() {
        let belge = include_str!("../../../ros/SOZLESME.md");
        let mut turler = std::collections::BTreeSet::new();
        for s in belge.lines().filter(|s| s.starts_with("{\"tur\"")) {
            let satir = coz(s);
            assert_ne!(satir, Satir::Taninmayan, "{s}");
            match &satir {
                Satir::Dugumler(p) => {
                    let d = &p.dugumler[0];
                    assert_eq!((d.tam_ad().as_str(), d.pid), ("/robot/lidar", Some(4321)));
                    assert_eq!(d.kanit, [Kanit::Kimlik, Kanit::Arguman]);
                    assert_eq!((d.durum, d.makine), (DugumDurumu::Var, Some(Makine::Bu)));
                }
                Satir::Olcum(o) => assert_eq!(o.topicler[0].hz, Some(10.0)),
                Satir::Topicler(t) => assert!(t.topicler[0].qos_uyumsuz),
                _ => {}
            }
            turler.insert(s.split('"').nth(3).unwrap());
        }
        assert_eq!(turler.len(), 9, "{turler:?}");
    }

    #[test]
    fn eksik_null_ve_bilinmeyen_sorun_cikarmaz() {
        let Satir::Dugumler(p) =
            coz(r#"{"tur":"dugumler","yeni":{"a":1},"dugumler":[{"ad":"a","uzay":"/","gizli":null,"kanit":["x",null]}]}"#)
        else {
            panic!()
        };
        let d = &p.dugumler[0];
        assert_eq!((d.tam_ad().as_str(), d.gizli, d.durum), ("/a", false, DugumDurumu::Bilinmiyor));
        assert_eq!(d.kanit, [Kanit::Bilinmiyor]);
        assert_eq!(coz(r#"{"tur":"gelecek","x":1}"#), Satir::Taninmayan);
        assert_eq!(coz(r#"{"tur":"hata","kod":"yeni"}"#), Satir::Hata(HataSatiri { kod: HataKodu::Bilinmiyor }));
        assert!(Satir::coz(b"{}").is_err());
        assert!(Satir::coz(b"{\"tur\":").is_err());
        assert!(Satir::coz(&[b'['; 5000]).is_err());
    }

    #[test]
    fn ros1_ayni_modele_oturur() {
        let hazir = coz(r#"{"tur":"hazir","ros":"noetic","rmw":null,"domain":null,"yalniz_yerel":true}"#);
        let Satir::Hazir(b) = hazir else { panic!() };
        assert_eq!((b.ros.as_str(), b.rmw, b.domain), ("noetic", None, None));
        let Satir::Durum(d) = coz(r#"{"tur":"durum","roscore":false,"sim_saati":null}"#) else { panic!() };
        assert_eq!((d.roscore, d.sim_saati), (Some(false), None));
    }

    #[test]
    fn topic_adi_kurali() {
        for iyi in ["/a", "/robot/tarama_2", "/_gizli/b"] {
            assert!(topic_gecerli(iyi), "{iyi}");
        }
        let uzun = format!("/{}", "a".repeat(256));
        for kotu in ["", "/", "a", "/a/", "//a", "/2a", "/a b", "/a\"", "/a\n", "/ş", "/a?", &uzun] {
            assert!(!topic_gecerli(kotu), "{kotu}");
        }
        assert_eq!(komut_satiri("izle", "/a"), "{\"komut\":\"izle\",\"topic\":\"/a\"}\n");
    }
}
