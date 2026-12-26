//! ROS olmadan inandırıcı veri: küçük bir gezer robot. Köprünün satırlarını üretir, aynı yoldan işlenir.
//!
//! Zamana bağlı saf hesaptır. Lidar her üç dakikada bir 25 saniye yavaşlar; ilki açılışta geçmiştedir.

use crate::sozlesme::{
    Dugum, DugumDurumu, DugumParcasi, Kanit, Kaybolan, Kesinlik, KopruYuku, Makine, OlcumDurumu, OlcumSatiri, Qos,
    RosBilgisi, Satir, SurecDurumu, Topic, TopicOlcumu, TopicParcasi, YasDurumu,
};

const DONGU_MS: u64 = 180_000;
const YAVAS_MS: std::ops::Range<u64> = 100_000..125_000;
const GECMIS_SN: u64 = 150;
/// Çekirdeğin verebileceği en büyük PID'in üstünde: gerçek bir programla karışmaz.
const ILK_PID: u32 = 4_200_000;

/// Ad, tür, hız, mesaj boyu, yaş, yayıncı, dinleyenler.
type TopicTanimi = (&'static str, &'static str, f64, f64, Option<f64>, &'static str, &'static [&'static str]);

const TOPICLER: [TopicTanimi; 7] = [
    ("/robot/goruntu", "sensor_msgs/msg/Image", 30.0, 921_664.0, Some(18.0), "kamera", &["nesne_bulucu"]),
    ("/robot/harita", "nav_msgs/msg/OccupancyGrid", 0.5, 160_080.0, Some(40.0), "konumlama", &["rota_planlayici"]),
    ("/robot/hiz_komutu", "geometry_msgs/msg/Twist", 20.0, 52.0, None, "rota_planlayici", &["motor_surucu"]),
    ("/robot/nesneler", "vision_msgs/msg/Detection2DArray", 14.0, 1_800.0, Some(65.0), "nesne_bulucu", &["rota_planlayici"]),
    ("/robot/odom", "nav_msgs/msg/Odometry", 50.0, 724.0, Some(1.2), "motor_surucu", &["konumlama", "rota_planlayici"]),
    ("/robot/tarama", "sensor_msgs/msg/LaserScan", 10.0, 2_940.0, Some(4.0), "lidar", &["konumlama", "rota_planlayici"]),
    ("/tf", "tf2_msgs/msg/TFMessage", 50.0, 180.0, None, "motor_surucu", &["konumlama", "rota_planlayici"]),
];

const DUGUMLER: [&str; 6] = ["kamera", "konumlama", "lidar", "motor_surucu", "nesne_bulucu", "rota_planlayici"];
const KAYIP: &str = "batarya_izleyici";

#[derive(Debug, Clone)]
pub struct Demo {
    baslangic_ms: u64,
}

impl Demo {
    /// Baştan izlenenler.
    pub const IZLENEN: [&'static str; 3] = ["/robot/goruntu", "/robot/odom", "/robot/tarama"];

    pub fn yeni(simdi_ms: u64) -> Self {
        Demo { baslangic_ms: simdi_ms }
    }

    /// O anın satırları. `gecmissiz` topic'ler için önce son dakikaların ölçümleri verilir.
    pub fn satirlar(&self, simdi_ms: u64, izlenen: &[String], gecmissiz: &[String], boy: usize) -> Vec<Satir> {
        let mut l = vec![
            Satir::Hazir(RosBilgisi {
                ros: "humble".into(),
                rmw: Some("rmw_fastrtps_cpp".into()),
                domain: Some(0),
                yalniz_yerel: Some(false),
            }),
            self.dugumler(simdi_ms),
            topicler(simdi_ms, izlenen),
        ];
        if !gecmissiz.is_empty() {
            let geri = GECMIS_SN.min(boy as u64);
            l.extend((1..=geri).rev().map(|sn| self.olcum(simdi_ms.saturating_sub(sn * 1000), gecmissiz)));
        }
        if !izlenen.is_empty() {
            l.push(self.olcum(simdi_ms, izlenen));
        }
        l.push(Satir::Durum(KopruYuku {
            zaman_ms: simdi_ms,
            cpu_yuzde: 1.4 + 0.3 * oynama(simdi_ms, 90) + 0.4 * izlenen.len() as f64,
            rss_bayt: 56_000_000,
            kesif_ms: Some(12.0 + 2.0 * oynama(simdi_ms, 91)),
            dugum_sayisi: DUGUMLER.len() as u32,
            topic_sayisi: TOPICLER.len() as u32,
            izlenen_sayisi: izlenen.len() as u32,
            ..Default::default()
        }));
        l
    }

    pub fn kaybolan(&self) -> Kaybolan {
        Kaybolan { dugum: format!("/robot/{KAYIP}"), zaman_ms: self.baslangic_ms.saturating_sub(40_000) }
    }

    fn yavas_mi(&self, zaman_ms: u64) -> bool {
        let gecen = (zaman_ms + GECMIS_SN * 1000).saturating_sub(self.baslangic_ms);
        YAVAS_MS.contains(&(gecen % DONGU_MS))
    }

    fn olcum(&self, zaman_ms: u64, izlenen: &[String]) -> Satir {
        let topicler = izlenen.iter().map(|t| self.topic_olcumu(zaman_ms, t)).collect();
        Satir::Olcum(OlcumSatiri { zaman_ms, pencere_ms: 5000, topicler })
    }

    fn topic_olcumu(&self, zaman_ms: u64, topic: &str) -> TopicOlcumu {
        let Some(sira) = TOPICLER.iter().position(|t| t.0 == topic) else {
            return TopicOlcumu { topic: topic.into(), durum: OlcumDurumu::YayinciYok, ..Default::default() };
        };
        let (_, tip, tam_hiz, boy, yas, yayinci, _) = TOPICLER[sira];
        let yavas = yayinci == "lidar" && self.yavas_mi(zaman_ms);
        let (hiz_kati, yas_kati) = if yavas { (0.6, 9.0) } else { (1.0, 1.0) };
        let o = oynama(zaman_ms, sira as u64);
        let hz = tam_hiz * hiz_kati * (1.0 + 0.015 * o);
        let aralik_ms = 1000.0 / hz;
        let yas = yas.map(|y| y * yas_kati * (1.0 + 0.2 * o));
        TopicOlcumu {
            topic: topic.into(),
            tip: Some(tip.into()),
            durum: OlcumDurumu::Olculuyor,
            birden_cok_tip: false,
            hz: Some(yuvarla(hz)),
            sapma_ms: Some(yuvarla(aralik_ms * if yavas { 0.35 } else { 0.03 } * (1.2 + o))),
            en_uzun_bosluk_ms: Some(yuvarla(aralik_ms * if yavas { 2.4 } else { 1.1 })),
            sessizlik_ms: Some(yuvarla(aralik_ms * (0.5 + 0.45 * oynama(zaman_ms, sira as u64 + 50)))),
            bayt_sn: Some((boy * hz).round()),
            yas_ms: yas.map(yuvarla),
            yas_en_cok_ms: yas.map(|y| yuvarla(y * 2.3)),
            yas_durumu: Some(if yas.is_some() { YasDurumu::Tamam } else { YasDurumu::BaslikYok }),
            mesaj_sayisi: ((zaman_ms + GECMIS_SN * 1000).saturating_sub(self.baslangic_ms) as f64 / 1000.0 * tam_hiz)
                as u64,
        }
    }

    fn dugumler(&self, simdi_ms: u64) -> Satir {
        let robot = |ad: &str| Dugum {
            ad: ad.into(),
            uzay: "/robot".into(),
            durum: DugumDurumu::Var,
            gorunme_ms: Some(self.baslangic_ms.saturating_sub(GECMIS_SN * 1000)),
            servisler: vec![format!("/robot/{ad}/get_parameters"), format!("/robot/{ad}/set_parameters")],
            makine: Some(Makine::Bu),
            ..Default::default()
        };
        let mut l: Vec<Dugum> = (DUGUMLER.iter().enumerate())
            .map(|(i, ad)| {
                // Kamera ile nesne bulucu aynı süreçte; konumlamanın süreci tahmin.
                let ortak = matches!(*ad, "kamera" | "nesne_bulucu");
                let olasi = *ad == "konumlama";
                Dugum {
                    ayni_adli: 1,
                    yayinlar: topic_adlari(|t| t.5 == *ad),
                    abonelikler: topic_adlari(|t| t.6.contains(ad)),
                    pid: Some(ILK_PID + if ortak { 0 } else { i as u32 }),
                    surec_baslangic: Some(1),
                    kesinlik: if olasi { Kesinlik::Olasi } else { Kesinlik::Kesin },
                    kanit: if olasi { vec![Kanit::Kimlik] } else { vec![Kanit::Kimlik, Kanit::Arguman] },
                    surec: Some(SurecDurumu::Calisiyor),
                    surecteki_node: Some(if ortak { 2 } else { 1 }),
                    ..robot(ad)
                }
            })
            .collect();
        let durum = DugumDurumu::Kayboldu;
        l.insert(0, Dugum { durum, kaybolma_ms: Some(self.kaybolan().zaman_ms), ..robot(KAYIP) });
        let (parca, parca_sayisi) = (1, 1);
        Satir::Dugumler(DugumParcasi { zaman_ms: simdi_ms, tur_no: 1, alinmayan: 0, parca, parca_sayisi, dugumler: l })
    }
}

fn topicler(zaman_ms: u64, izlenen: &[String]) -> Satir {
    let qos = |guvenilirlik: &str| Qos {
        guvenilirlik: Some(guvenilirlik.into()),
        kalicilik: Some("volatile".into()),
        canlilik: Some("automatic".into()),
        ..Default::default()
    };
    let topicler = (TOPICLER.iter())
        .map(|(ad, tip, _, _, _, yayinci, dinleyen)| {
            // Yayıncı best_effort yollar, dinleyen reliable ister: birbirlerini duyamazlar.
            let uyumsuz = *yayinci == "nesne_bulucu";
            Topic {
                ad: (*ad).into(),
                tipler: vec![(*tip).into()],
                yayinci_sayisi: 1,
                abone_sayisi: dinleyen.len() as u32,
                yayin_qos: vec![qos(if uyumsuz { "best_effort" } else { "reliable" })],
                abone_qos: vec![qos("reliable")],
                qos_uyumsuz: uyumsuz,
                izleniyor: izlenen.iter().any(|i| i == ad),
                ..Default::default()
            }
        })
        .collect();
    Satir::Topicler(TopicParcasi { zaman_ms, tur_no: 1, alinmayan: 0, parca: 1, parca_sayisi: 1, topicler })
}

fn topic_adlari(kosul: impl Fn(&TopicTanimi) -> bool) -> Vec<String> {
    TOPICLER.iter().filter(|t| kosul(t)).map(|t| t.0.to_owned()).collect()
}

fn yuvarla(d: f64) -> f64 {
    (d * 100.0).round() / 100.0
}

/// -1 ile 1 arasında, aynı saniye ve tohum için hep aynı değer (splitmix64).
fn oynama(zaman_ms: u64, tohum: u64) -> f64 {
    let mut x = (zaman_ms / 1000).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ tohum.wrapping_mul(0xD6E8_FEB8_6659_FD93);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 31;
    x as f64 / u64::MAX as f64 * 2.0 - 1.0
}

#[cfg(test)]
mod testler {
    use super::*;
    use crate::{gecmis::dususler, HizAyari, Nokta};

    #[test]
    fn lidar_dususu_kurala_yakalanir_otekiler_yakalanmaz() {
        let d = Demo::yeni(1_700_000_000_000);
        for (topic, beklenen) in [("/robot/tarama", 1), ("/robot/odom", 0), ("/robot/harita", 0)] {
            let noktalar: Vec<Nokta> = (0..GECMIS_SN)
                .map(|i| {
                    let zaman_ms = d.baslangic_ms - (GECMIS_SN - i) * 1000;
                    Nokta { zaman_ms, hz: d.topic_olcumu(zaman_ms, topic).hz, yas_ms: None }
                })
                .collect();
            let l = dususler(&noktalar, &HizAyari::default());
            assert_eq!(l.len(), beklenen, "{topic}: {l:?}");
            assert!(l.iter().all(|x| !x.suruyor && x.bitis_ms - x.baslangic_ms == 25_000), "{l:?}");
        }
    }

    #[test]
    fn dugum_ve_topicler_tutarli() {
        for (ad, .., yayinci, dinleyen) in TOPICLER {
            assert!(crate::sozlesme::topic_gecerli(ad));
            assert!(DUGUMLER.contains(&yayinci) && dinleyen.iter().all(|d| DUGUMLER.contains(d)), "{ad}");
        }
        assert!(Demo::IZLENEN.iter().all(|i| TOPICLER.iter().any(|t| t.0 == *i)));
    }
}
