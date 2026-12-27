use crate::metin::DilSecimi;
use crate::olcum::{GpuEki, GpuSatici};
use serde_yaml_ng::Value;
use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};

const VARSAYILAN: &str = include_str!("../../../config/varsayilan.yaml");
const EN_BUYUK_DOSYA: u64 = 64 * 1024;
/// ROS köprüsü aynı anda en çok bu kadar topic dinler.
pub const EN_COK_ROS_TOPIC: usize = 8;
const EN_UZUN_ROS_TOPIC: usize = 256;
const EN_COK_BEKLENEN_HZ: usize = 32;
const BEKLENEN_HZ_ARALIGI: std::ops::RangeInclusive<f64> = 0.01..=10_000.0;
const EN_BUYUK_ROS_DOMAIN: u32 = 232;

#[derive(Debug, Clone, PartialEq)]
pub struct Ayar {
    pub acilis_gecikmesi_sn: u64,
    pub yenileme_ms: u64,
    pub gpu_yenileme_ms: u64,
    pub gpu_tarama_sn: u64,
    pub gpu_uyku_firsati_sn: u64,
    pub cpu_bicimi: String,
    pub gpu_bicimi: String,
    pub gpu_goster: bool,
    pub gpu_secimi: GpuSecimi,
    /// Kırmızı, yeşil, mavi.
    pub cpu_rengi: [u8; 3],
    pub gpu_rengi: [u8; 3],
    pub cpu_sicaklik_uyari_c: u64,
    pub cpu_sicaklik_kritik_c: u64,
    pub gpu_sicaklik_uyari_c: u64,
    pub gpu_sicaklik_kritik_c: u64,
    pub gecmis_sn: u64,
    pub kara_kutu: KaraKutuAyari,
    pub teshis: TeshisAyari,
    pub bildirim: BildirimAyari,
    pub yuzen_gosterge: YuzenGostergeAyari,
}

/// Üst barda gösterilecek kart.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum GpuSecimi {
    /// Harici kart varsa o, yoksa paylaşımlı.
    #[default]
    Otomatik,
    Satici(GpuSatici),
}

impl GpuSecimi {
    fn metinden(metin: &str) -> Option<Self> {
        Some(match metin {
            "otomatik" => GpuSecimi::Otomatik,
            "nvidia" => GpuSecimi::Satici(GpuSatici::Nvidia),
            "intel" => GpuSecimi::Satici(GpuSatici::Intel),
            "amd" => GpuSecimi::Satici(GpuSatici::Amd),
            _ => return None,
        })
    }

    /// Kartın `Olcum::gpular` içindeki sırası. Seçilen satıcının kartı yoksa otomatik seçilir.
    pub fn sec(self, kartlar: &[GpuEki]) -> usize {
        let secilen = match self {
            GpuSecimi::Satici(s) => kartlar.iter().position(|k| k.satici == s),
            GpuSecimi::Otomatik => None,
        };
        secilen.or_else(|| kartlar.iter().position(|k| !k.paylasimli)).unwrap_or(0)
    }
}

/// Alanların açıklaması `config/varsayilan.yaml` dosyasında.
#[derive(Debug, Clone, PartialEq)]
pub struct KaraKutuAyari {
    pub acik: bool,
    pub ayrinti_saat: u64,
    pub ozet_gun: u64,
    pub ayrinti_araligi_sn: u64,
    pub ozet_araligi_dk: u64,
    pub yazma_araligi_sn: u64,
    pub program_araligi_sn: u64,
    pub cpu_sicrama_yuzde: u64,
    pub ram_sicrama_yuzde: u64,
    pub gpu_guc_araligi_sn: u64,
    pub gpu_kisitlama_yuzde: u64,
    pub en_cok_mb: u64,
    pub ros_kaydi: bool,
    /// Geçerli, yinelenmeyen adlar; en çok `EN_COK_ROS_TOPIC`.
    pub ros_topicleri: Vec<String>,
    /// `None`: ortamdaki `ROS_DOMAIN_ID`, o da yoksa 0.
    pub ros_domain_id: Option<u32>,
}

/// Alanların açıklaması `config/varsayilan.yaml` dosyasında.
#[derive(Debug, Clone, PartialEq)]
pub struct TeshisAyari {
    pub pencere_sn: u64,
    pub en_az_sn: u64,
    pub isi_kisma_yuzde: u64,
    pub bellek_bekleme_yuzde: u64,
    pub bellek_az_yuzde: u64,
    pub takas_mb_sn: u64,
    pub disk_bekleme_yuzde: u64,
    pub disk_mesgul_yuzde: u64,
    pub disk_program_payi_yuzde: u64,
    pub cpu_doygun_yuzde: u64,
    pub cpu_bekleme_yuzde: u64,
    pub program_payi_yuzde: u64,
    pub gpu_doygun_yuzde: u64,
    pub gpu_guc_kullanim_yuzde: u64,
    pub ros_dusus_yuzde: u64,
    pub ros_tolerans_yuzde: u64,
    pub ros_ogrenme_sn: u64,
    pub ros_gecmis_sn: u64,
    pub ros_en_az_sn: u64,
    pub ros_pay_sn: u64,
    pub ros_eslik_sn: u64,
    /// Dosyada `kara_kutu.ros_beklenen_hz`. Topic'in tam adı -> beklenen Hz; olmayan topic'te hız öğrenilir.
    /// Robotik sayfası da bunu kullanır.
    pub ros_beklenen_hz: BTreeMap<String, f64>,
}

/// Alanların açıklaması `config/varsayilan.yaml` dosyasında.
#[derive(Debug, Clone, PartialEq)]
pub struct BildirimAyari {
    pub acik: bool,
    pub pencere_sn: u64,
    pub en_az_sn: u64,
    pub sessizlik_dk: u64,
}

/// Alanların açıklaması `config/varsayilan.yaml` dosyasında.
#[derive(Debug, Clone, PartialEq)]
pub struct YuzenGostergeAyari {
    pub yoklama_ms: u64,
    pub fps_yenileme_ms: u64,
    pub grafik_sn: u64,
}

/// `$XDG_CONFIG_HOME/sysblackbox/ayar.yaml` ya da `~/.config/...`.
pub fn kullanici_ayar_yolu() -> Option<PathBuf> {
    let kok = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".config")))?;
    Some(kok.join("sysblackbox/ayar.yaml"))
}

/// Panelin ayar dosyasının yanına yazdığı `dil.yaml`. Yoksa ya da bozuksa sistem dili.
pub fn dil_secimi() -> DilSecimi {
    let yol = kullanici_ayar_yolu().map(|y| y.with_file_name("dil.yaml"));
    dil_metinden(yol.and_then(|y| sinirli_oku(&y)).as_deref().unwrap_or(""))
}

fn dil_metinden(metin: &str) -> DilSecimi {
    let v: Value = serde_yaml_ng::from_str(metin).unwrap_or(Value::Null);
    v.get("dil").and_then(|d| DilSecimi::anahtardan(d.as_str()?)).unwrap_or_default()
}

impl Ayar {
    /// Kullanıcı dosyasını varsayılanların üstüne okur. Asla hata vermez.
    pub fn yukle() -> Self {
        let metin = kullanici_ayar_yolu().and_then(|y| sinirli_oku(&y));
        Self::metinden(metin.as_deref().unwrap_or(""))
    }

    pub fn metinden(kullanici: &str) -> Self {
        let v: Value = serde_yaml_ng::from_str(VARSAYILAN).expect("gömülü varsayılan ayar geçerli olmalı");
        let k: Value = serde_yaml_ng::from_str(kullanici).unwrap_or(Value::Null);
        let sayi = |bolum: &str, ad: &str, az: u64, cok: u64| {
            let al = |d: &Value| d.get(bolum)?.get(ad)?.as_u64().filter(|s| (az..=cok).contains(s));
            al(&k).or_else(|| al(&v)).expect("varsayılan sayı aralıkta olmalı")
        };
        let ust_bar = |d: &Value, ad: &str| d.get("ust_bar")?.get(ad).cloned();
        let bicim = |ad: &str| {
            let al = |d: &Value| {
                let s = ust_bar(d, ad)?.as_str()?.to_owned();
                (!s.trim().is_empty() && s.chars().count() <= 80 && !s.chars().any(char::is_control)).then_some(s)
            };
            al(&k).or_else(|| al(&v)).expect("varsayılan biçim geçerli olmalı")
        };
        let renk = |ad: &str| {
            let al = |d: &Value| renk_coz(ust_bar(d, ad)?.as_str()?);
            al(&k).or_else(|| al(&v)).expect("varsayılan renk geçerli olmalı")
        };
        let gpu_goster = |d: &Value| ust_bar(d, "gpu_goster")?.as_bool();
        let gpu_secimi = |d: &Value| GpuSecimi::metinden(ust_bar(d, "gpu_secimi")?.as_str()?);
        let kutu_acik = |d: &Value| d.get("kara_kutu")?.get("acik")?.as_bool();
        let ros_kaydi = |d: &Value| d.get("kara_kutu")?.get("ros_kaydi")?.as_bool();
        let ros_topicleri = |d: &Value| Some(topic_listesi(d.get("kara_kutu")?.get("ros_topicleri")?.as_sequence()?));
        let ros_domain_id = |d: &Value| {
            let no = d.get("kara_kutu")?.get("ros_domain_id")?.as_u64()?;
            u32::try_from(no).ok().filter(|n| *n <= EN_BUYUK_ROS_DOMAIN)
        };
        let ros_beklenen_hz = |d: &Value| Some(topic_hizlari(d.get("kara_kutu")?.get("ros_beklenen_hz")?.as_mapping()?));
        let bildirim_acik = |d: &Value| d.get("bildirim")?.get("acik")?.as_bool();
        let kutu = |ad: &str, az: u64, cok: u64| sayi("kara_kutu", ad, az, cok);
        let teshis = |ad: &str, az: u64, cok: u64| sayi("teshis", ad, az, cok);
        let bildirim = |ad: &str, az: u64, cok: u64| sayi("bildirim", ad, az, cok);
        let yuzen = |ad: &str, az: u64, cok: u64| sayi("yuzen_gosterge", ad, az, cok);
        Ayar {
            acilis_gecikmesi_sn: sayi("ajan", "acilis_gecikmesi_sn", 0, 300),
            yenileme_ms: sayi("ajan", "yenileme_ms", 250, 10_000),
            gpu_yenileme_ms: sayi("ajan", "gpu_yenileme_ms", 500, 30_000),
            gpu_tarama_sn: sayi("ajan", "gpu_tarama_sn", 2, 300),
            gpu_uyku_firsati_sn: sayi("ajan", "gpu_uyku_firsati_sn", 0, 600),
            cpu_bicimi: bicim("cpu_bicimi"),
            gpu_bicimi: bicim("gpu_bicimi"),
            gpu_goster: gpu_goster(&k).or_else(|| gpu_goster(&v)).expect("varsayılan gpu_goster geçerli olmalı"),
            gpu_secimi: gpu_secimi(&k).or_else(|| gpu_secimi(&v)).expect("varsayılan gpu_secimi geçerli olmalı"),
            cpu_rengi: renk("cpu_rengi"),
            gpu_rengi: renk("gpu_rengi"),
            cpu_sicaklik_uyari_c: sayi("esikler", "cpu_sicaklik_uyari_c", 30, 110),
            cpu_sicaklik_kritik_c: sayi("esikler", "cpu_sicaklik_kritik_c", 30, 110),
            gpu_sicaklik_uyari_c: sayi("esikler", "gpu_sicaklik_uyari_c", 30, 110),
            gpu_sicaklik_kritik_c: sayi("esikler", "gpu_sicaklik_kritik_c", 30, 110),
            gecmis_sn: sayi("grafik", "gecmis_sn", 30, 3600),
            kara_kutu: KaraKutuAyari {
                acik: kutu_acik(&k).or_else(|| kutu_acik(&v)).expect("varsayılan kara_kutu.acik geçerli olmalı"),
                ayrinti_saat: kutu("ayrinti_saat", 1, 168),
                ozet_gun: kutu("ozet_gun", 1, 365),
                ayrinti_araligi_sn: kutu("ayrinti_araligi_sn", 5, 60),
                ozet_araligi_dk: kutu("ozet_araligi_dk", 1, 60),
                yazma_araligi_sn: kutu("yazma_araligi_sn", 10, 600),
                program_araligi_sn: kutu("program_araligi_sn", 10, 600),
                cpu_sicrama_yuzde: kutu("cpu_sicrama_yuzde", 5, 100),
                ram_sicrama_yuzde: kutu("ram_sicrama_yuzde", 1, 100),
                gpu_guc_araligi_sn: kutu("gpu_guc_araligi_sn", 2, 60),
                gpu_kisitlama_yuzde: kutu("gpu_kisitlama_yuzde", 0, 100),
                en_cok_mb: kutu("en_cok_mb", 4, 1024),
                ros_kaydi: ros_kaydi(&k).or_else(|| ros_kaydi(&v)).expect("varsayılan ros_kaydi geçerli olmalı"),
                ros_topicleri: ros_topicleri(&k)
                    .or_else(|| ros_topicleri(&v))
                    .expect("varsayılan ros_topicleri geçerli olmalı"),
                ros_domain_id: ros_domain_id(&k).or_else(|| ros_domain_id(&v)),
            },
            teshis: TeshisAyari {
                pencere_sn: teshis("pencere_sn", 20, 600),
                en_az_sn: teshis("en_az_sn", 5, 600),
                isi_kisma_yuzde: teshis("isi_kisma_yuzde", 1, 100),
                bellek_bekleme_yuzde: teshis("bellek_bekleme_yuzde", 1, 100),
                bellek_az_yuzde: teshis("bellek_az_yuzde", 1, 50),
                takas_mb_sn: teshis("takas_mb_sn", 1, 10_000),
                disk_bekleme_yuzde: teshis("disk_bekleme_yuzde", 1, 100),
                disk_mesgul_yuzde: teshis("disk_mesgul_yuzde", 1, 100),
                disk_program_payi_yuzde: teshis("disk_program_payi_yuzde", 1, 100),
                cpu_doygun_yuzde: teshis("cpu_doygun_yuzde", 1, 100),
                cpu_bekleme_yuzde: teshis("cpu_bekleme_yuzde", 1, 100),
                program_payi_yuzde: teshis("program_payi_yuzde", 1, 100),
                gpu_doygun_yuzde: teshis("gpu_doygun_yuzde", 1, 100),
                gpu_guc_kullanim_yuzde: teshis("gpu_guc_kullanim_yuzde", 1, 100),
                ros_dusus_yuzde: teshis("ros_dusus_yuzde", 5, 95),
                ros_tolerans_yuzde: teshis("ros_tolerans_yuzde", 1, 50),
                ros_ogrenme_sn: teshis("ros_ogrenme_sn", 10, 600),
                ros_gecmis_sn: teshis("ros_gecmis_sn", 60, 3600),
                ros_en_az_sn: teshis("ros_en_az_sn", 5, 600),
                ros_pay_sn: teshis("ros_pay_sn", 0, 60),
                ros_eslik_sn: teshis("ros_eslik_sn", 5, 600),
                ros_beklenen_hz: ros_beklenen_hz(&k).unwrap_or_default(),
            },
            bildirim: BildirimAyari {
                acik: bildirim_acik(&k)
                    .or_else(|| bildirim_acik(&v))
                    .expect("varsayılan bildirim.acik geçerli olmalı"),
                pencere_sn: bildirim("pencere_sn", 30, 1800),
                en_az_sn: bildirim("en_az_sn", 30, 1800),
                sessizlik_dk: bildirim("sessizlik_dk", 1, 1440),
            },
            yuzen_gosterge: YuzenGostergeAyari {
                yoklama_ms: yuzen("yoklama_ms", 250, 5000),
                fps_yenileme_ms: yuzen("fps_yenileme_ms", 500, 10_000),
                grafik_sn: yuzen("grafik_sn", 15, 600),
            },
        }
    }
}

fn topic_listesi(liste: &[Value]) -> Vec<String> {
    let mut sonuc: Vec<String> = Vec::new();
    for t in liste.iter().filter_map(Value::as_str).filter(|t| ros_topic_gecerli(t)) {
        if sonuc.len() < EN_COK_ROS_TOPIC && !sonuc.iter().any(|s| s == t) {
            sonuc.push(t.to_owned());
        }
    }
    sonuc
}

/// Geçersiz ad ya da hız atlanır, ötekiler alınır; sınırı aşanlarda dosyada önce yazılan kalır.
fn topic_hizlari(esleme: &serde_yaml_ng::Mapping) -> BTreeMap<String, f64> {
    let gecerli = |(t, hz): (&Value, &Value)| {
        let t = t.as_str().filter(|t| ros_topic_gecerli(t))?;
        Some((t.to_owned(), hz.as_f64().filter(|h| BEKLENEN_HZ_ARALIGI.contains(h))?))
    };
    esleme.iter().filter_map(gecerli).take(EN_COK_BEKLENEN_HZ).collect()
}

/// Köprünün kuralının aynısı (`robotik::sozlesme::topic_gecerli`); eşitliği ajanın testi denetler.
pub fn ros_topic_gecerli(ad: &str) -> bool {
    let parca = |p: &str| {
        !p.is_empty()
            && !p.starts_with(|c: char| c.is_ascii_digit())
            && p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    };
    ad.len() <= EN_UZUN_ROS_TOPIC && ad.strip_prefix('/').is_some_and(|a| a.split('/').all(parca))
}

/// `#RRGGBB`
fn renk_coz(metin: &str) -> Option<[u8; 3]> {
    let onalti = metin.strip_prefix('#').filter(|r| r.len() == 6 && r.bytes().all(|b| b.is_ascii_hexdigit()))?;
    let [_, r, g, b] = u32::from_str_radix(onalti, 16).ok()?.to_be_bytes();
    Some([r, g, b])
}

pub(crate) fn sinirli_oku(yol: &Path) -> Option<String> {
    if !std::fs::metadata(yol).ok()?.is_file() {
        return None;
    }
    let mut metin = String::new();
    let dosya = std::fs::File::open(yol).ok()?;
    dosya.take(EN_BUYUK_DOSYA + 1).read_to_string(&mut metin).ok()?;
    (metin.len() as u64 <= EN_BUYUK_DOSYA).then_some(metin)
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn bos_ve_bozuk_dosya_varsayilana_duser() {
        let v = Ayar::metinden("");
        assert_eq!(v.acilis_gecikmesi_sn, 10);
        assert_eq!(Ayar::metinden("{{{ bozuk"), v);
        assert_eq!(Ayar::metinden("ajan: [1, 2]"), v);
    }

    #[test]
    fn gecerli_deger_alinir_aralik_disi_atilir() {
        let a = Ayar::metinden("ajan: {yenileme_ms: 500, gpu_yenileme_ms: 1, acilis_gecikmesi_sn: -5}");
        assert_eq!((a.yenileme_ms, a.gpu_yenileme_ms, a.acilis_gecikmesi_sn), (500, 2000, 10));
    }

    #[test]
    fn ust_bar_ayarlari() {
        let v = Ayar::metinden("");
        assert!(v.gpu_goster);
        assert_eq!(v.cpu_rengi, [0x35, 0xC5, 0xF0]);
        let a = Ayar::metinden("ust_bar: {gpu_goster: false, cpu_rengi: '#ff8000', gpu_rengi: '#12é45', cpu_bicimi: 5}");
        assert_eq!((a.gpu_goster, a.cpu_rengi), (false, [255, 128, 0]));
        assert_eq!((a.gpu_rengi, a.cpu_bicimi), (v.gpu_rengi, v.cpu_bicimi));
    }

    #[test]
    fn ust_bar_karti_secilir() {
        let secim = |m: &str| Ayar::metinden(&format!("ust_bar: {{gpu_secimi: {m}}}")).gpu_secimi;
        let kart = |satici, paylasimli| GpuEki { satici, paylasimli, ..Default::default() };
        let iki = [kart(GpuSatici::Nvidia, false), kart(GpuSatici::Intel, true)];
        assert_eq!([secim("otomatik").sec(&iki), secim("nvidia").sec(&iki), secim("intel").sec(&iki)], [0, 0, 1]);
        // Seçilen satıcı yoksa ve bozuk değerde otomatik.
        assert_eq!((secim("amd").sec(&iki), secim("[1]")), (0, GpuSecimi::Otomatik));
        assert_eq!((secim("nvidia").sec(&iki[1..]), secim("otomatik").sec(&[])), (0, 0));
    }

    #[test]
    fn kara_kutu_ve_teshis_ayarlari() {
        let v = Ayar::metinden("");
        assert!(v.kara_kutu.acik);
        assert_eq!((v.kara_kutu.ayrinti_saat, v.kara_kutu.ozet_gun), (24, 30));
        assert!(v.teshis.en_az_sn <= v.teshis.pencere_sn);
        let a = Ayar::metinden("kara_kutu: {acik: false, ozet_gun: 7, en_cok_mb: 1}\nteshis: {pencere_sn: 30}");
        assert_eq!((a.kara_kutu.acik, a.kara_kutu.ozet_gun, a.teshis.pencere_sn), (false, 7, 30));
        assert_eq!(a.kara_kutu.en_cok_mb, v.kara_kutu.en_cok_mb);
    }

    #[test]
    fn ros_kaydi_ayarlari() {
        let v = Ayar::metinden("").kara_kutu;
        assert!(!v.ros_kaydi && v.ros_topicleri.is_empty());
        let oku = |m: &str| Ayar::metinden(&format!("kara_kutu: {{ros_kaydi: true, ros_topicleri: {m}}}")).kara_kutu;
        let a = oku(r#"["/scan", "scan", "/scan", 5, "/a b", "/2a", "/a/", "/robot/odom", [x], "/a\n"]"#);
        assert!(a.ros_kaydi);
        assert_eq!(a.ros_topicleri, ["/scan", "/robot/odom"]);
        let cok: Vec<String> = (0..20).map(|i| format!("/t{i}")).collect();
        assert_eq!(oku(&format!("{cok:?}")).ros_topicleri, cok[..EN_COK_ROS_TOPIC]);
        for bozuk in ["/scan", "5", "{a: 1}", "null"] {
            assert!(oku(bozuk).ros_topicleri.is_empty(), "{bozuk}");
        }
        assert!(!Ayar::metinden("kara_kutu: {ros_kaydi: evet}").kara_kutu.ros_kaydi);
        let domain = |m: &str| Ayar::metinden(&format!("kara_kutu: {{ros_domain_id: {m}}}")).kara_kutu.ros_domain_id;
        assert_eq!((v.ros_domain_id, domain("0"), domain("232")), (None, Some(0), Some(232)));
        for bozuk in ["", "233", "-1", "4294967296", "1.5", "abc", "[1]"] {
            assert_eq!(domain(bozuk), None, "{bozuk}");
        }
        let t = Ayar::metinden("teshis: {ros_dusus_yuzde: 99, ros_pay_sn: 0}").teshis;
        assert_eq!((t.ros_dusus_yuzde, t.ros_pay_sn), (20, 0));
    }

    #[test]
    fn beklenen_hiz_ayari() {
        let oku = |m: &str| Ayar::metinden(&format!("kara_kutu: {{ros_beklenen_hz: {m}}}")).teshis.ros_beklenen_hz;
        assert!(Ayar::metinden("").teshis.ros_beklenen_hz.is_empty());
        let karisik = oku(r#"{/scan: 10, "/odom": 49.5, scan: 5, /a: 0, /b: -1, /c: 10001, /d: .inf, /e: .nan, /f: x, 5: 5}"#);
        assert_eq!(karisik, [("/odom".to_string(), 49.5), ("/scan".to_string(), 10.0)].into());
        let cok: Vec<String> = (0..50).map(|i| format!("/t{i}: 5")).collect();
        assert_eq!(oku(&format!("{{{}}}", cok.join(", "))).len(), EN_COK_BEKLENEN_HZ);
        for bozuk in ["", "5", "[/scan]", "null", "{}"] {
            assert!(oku(bozuk).is_empty(), "{bozuk}");
        }
        // Varsayılan dosyadaki kapalı örnek, işareti kaldırılınca geçerli olmalı.
        let acik = VARSAYILAN.replace("  # ros_beklenen_hz:", "  ros_beklenen_hz:");
        assert_eq!(Ayar::metinden(&acik).teshis.ros_beklenen_hz.len(), 2);
    }

    #[test]
    fn bildirim_ayarlari() {
        let v = Ayar::metinden("").bildirim;
        assert!(!v.acik && v.en_az_sn <= v.pencere_sn);
        let a = Ayar::metinden("bildirim: {acik: true, sessizlik_dk: 0, en_az_sn: 60}").bildirim;
        assert_eq!((a.acik, a.sessizlik_dk, a.en_az_sn), (true, v.sessizlik_dk, 60));
        assert!(!Ayar::metinden("bildirim: {acik: evet}").bildirim.acik);
    }

    #[test]
    fn yuzen_gosterge_ayarlari() {
        let v = Ayar::metinden("").yuzen_gosterge;
        assert_eq!((v.yoklama_ms, v.fps_yenileme_ms, v.grafik_sn), (500, 1000, 60));

        let gecerli = Ayar::metinden(
            "yuzen_gosterge: {yoklama_ms: 250, fps_yenileme_ms: 10000, grafik_sn: 15}",
        )
        .yuzen_gosterge;
        assert_eq!(
            (gecerli.yoklama_ms, gecerli.fps_yenileme_ms, gecerli.grafik_sn),
            (250, 10_000, 15)
        );

        let ust_sinir = Ayar::metinden(
            "yuzen_gosterge: {yoklama_ms: 5000, fps_yenileme_ms: 500, grafik_sn: 600}",
        )
        .yuzen_gosterge;
        assert_eq!(
            (ust_sinir.yoklama_ms, ust_sinir.fps_yenileme_ms, ust_sinir.grafik_sn),
            (5000, 500, 600)
        );

        let aralik_disi = Ayar::metinden(
            "yuzen_gosterge: {yoklama_ms: 249, fps_yenileme_ms: 10001, grafik_sn: 14}",
        )
        .yuzen_gosterge;
        assert_eq!(aralik_disi, v);

        let aralik_disi_ust = Ayar::metinden(
            "yuzen_gosterge: {yoklama_ms: 5001, fps_yenileme_ms: 499, grafik_sn: 601}",
        )
        .yuzen_gosterge;
        assert_eq!(aralik_disi_ust, v);

        for bozuk in [
            "yuzen_gosterge: {yoklama_ms: -1, fps_yenileme_ms: '1000', grafik_sn: true}",
            "yuzen_gosterge: {yoklama_ms: 1.5, fps_yenileme_ms: [1000], grafik_sn: null}",
            "yuzen_gosterge: [1, 2, 3]",
        ] {
            assert_eq!(Ayar::metinden(bozuk).yuzen_gosterge, v, "{bozuk}");
        }
    }

    #[test]
    fn dil_dosyasi() {
        assert_eq!(dil_metinden("# seçim\ndil: en\n"), DilSecimi::En);
        assert_eq!(dil_metinden("dil: \"tr\""), DilSecimi::Tr);
        for bozuk in ["", "dil: xx", "dil: [1]", "{{{"] {
            assert_eq!(dil_metinden(bozuk), DilSecimi::Sistem, "{bozuk}");
        }
    }
}
