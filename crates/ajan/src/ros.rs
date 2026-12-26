//! Kara kutunun isteğe bağlı ROS kaydı: köprüyü çalıştırır, izlenen topic'lerin hız ve yaşını, kaybolan
//! node'ları verir. Köprü ayrı süreçtir, `robotik` onu kendi iş parçacığında yönetir; buradaki hiçbir çağrı
//! köprüyü beklemez. Köprü çökerse yalnız ROS alanı boş kalır.

use ortak::ayar::KaraKutuAyari;
use ortak::kayit::{Deger, Hiz, KaybolanDugum, RosKaydi, TopicKaydi};
use robotik::sozlesme::{Dugum, DugumDurumu, Kaybolan};
use robotik::{Durum, Goruntu, Izlenen, Kopru, Nokta};

/// Topic başına tutulan nokta. Saniyede bir nokta gelir, ajan en geç 10 saniyede bir okur.
const GECMIS_BOYU: usize = 30;

pub struct RosKaydedici {
    kopru: Kopru,
    /// Son okunan görüntü ve onun içinde kayda girmiş son veriler.
    degisim_no: u64,
    son_nokta_ms: u64,
    son_kaybolan: Option<Kaybolan>,
    durma_bildirildi: bool,
}

impl RosKaydedici {
    /// Ayardan kapalıysa `None`; o zaman ne süreç ne iş parçacığı açılır.
    pub fn ac(ayar: &KaraKutuAyari) -> Option<Self> {
        let kopru_ayari = robotik::Ayar {
            gecmis_boyu: GECMIS_BOYU,
            domain: ayar.ros_domain_id,
            ..Default::default()
        };
        (ayar.acik && ayar.ros_kaydi).then(|| Self::yeni(&ayar.ros_topicleri, kopru_ayari))
    }

    fn yeni(topicler: &[String], kopru_ayari: robotik::Ayar) -> Self {
        let kopru = Kopru::yeni(kopru_ayari);
        for t in topicler {
            if kopru.izle(t).is_err() {
                eprintln!("ROS kaydı: topic izlenemiyor: {t}");
            }
        }
        kopru.baslat();
        RosKaydedici { kopru, degisim_no: 0, son_nokta_ms: 0, son_kaybolan: None, durma_bildirildi: false }
    }

    /// Önceki çağrıdan beri gelenler. Yeni veri yoksa `None`: eski değer yinelenmez.
    pub fn al(&mut self) -> Option<RosKaydi> {
        let g = self.kopru.goruntu();
        if g.degisim_no == self.degisim_no {
            return None;
        }
        self.degisim_no = g.degisim_no;
        self.durmayi_bildir(&g.durum);
        self.goruntuden(&g)
    }

    fn goruntuden(&mut self, g: &Goruntu) -> Option<RosKaydi> {
        let en_yeni = g.izlenenler.iter().filter_map(|i| i.gecmis.noktalar().next_back()).map(|n| n.zaman_ms).max();
        // Saat geri alındıysa geçmiş boşaltılmıştır, kalan noktaların hepsi yenidir.
        let once = if en_yeni < Some(self.son_nokta_ms) { 0 } else { self.son_nokta_ms };
        self.son_nokta_ms = en_yeni.unwrap_or(0);
        // Köprü durunca `yuk` boşalır; eski listeler o anı anlatmaz.
        let calisan = g.yuk.as_ref();
        let gorunur = |d: &&Dugum| !d.kendi && !d.gizli && d.durum != DugumDurumu::Kayboldu;
        let kayit = RosKaydi {
            topicler: g.izlenenler.iter().filter_map(|i| topic_ozeti(i, once)).collect(),
            kaybolanlar: self.yeni_kaybolanlar(&g.kaybolanlar),
            kaybolan_fazla: 0,
            domain: calisan.and_then(|_| g.ros.as_ref()?.domain),
            // İlk tarama bitmeden boş liste "node yok" demek değildir.
            dugum_sayisi: calisan.and_then(|y| y.kesif_ms).map(|_| g.dugumler.iter().filter(gorunur).count() as u32),
        };
        (kayit != RosKaydi::default()).then_some(kayit)
    }

    /// Köprünün listesi sınırlıdır, eskiler baştan düşer. Son görülen listede yoksa hepsi yenidir.
    fn yeni_kaybolanlar(&mut self, liste: &[Kaybolan]) -> Vec<KaybolanDugum> {
        let son = self.son_kaybolan.as_ref();
        let bas = liste.iter().rposition(|k| Some(k) == son).map_or(0, |i| i + 1);
        if let Some(k) = liste.last() {
            self.son_kaybolan = Some(k.clone());
        }
        liste[bas..]
            .iter()
            // Gizli node'lar komut satırı araçlarınındır; her `ros2` komutunda gelip giderler.
            .filter(|k| !k.dugum.contains("/_"))
            .map(|k| KaybolanDugum { ad: k.dugum.clone(), son_gorulme_ms: k.zaman_ms })
            .collect()
    }

    fn durmayi_bildir(&mut self, durum: &Durum) {
        let neden = match durum {
            Durum::RosYok => "ROS bulunamadı",
            Durum::KopruYok => "ROS köprüsü kurulu değil",
            Durum::SurumUyusmuyor { .. } => "ROS köprüsünün sürümü uymuyor",
            Durum::Hata { sonraki_deneme_ms: None, .. } => "ROS köprüsü çalışmıyor, vazgeçildi",
            _ => return,
        };
        if !std::mem::replace(&mut self.durma_bildirildi, true) {
            eprintln!("ROS kaydı durdu: {neden}. Kara kutunun kalanı sürüyor.");
        }
    }
}

/// `once_ms`den sonraki noktaların özeti; ölçülmüş nokta yoksa `None`.
fn topic_ozeti(i: &Izlenen, once_ms: u64) -> Option<TopicKaydi> {
    let yeni: Vec<&Nokta> = i.gecmis.noktalar().filter(|n| n.zaman_ms > once_ms).collect();
    let ortalama = |d: &[f64]| (!d.is_empty()).then(|| d.iter().sum::<f64>() / d.len() as f64);
    let hizlar: Vec<f64> = yeni.iter().filter_map(|n| n.hz).collect();
    let yaslar: Vec<f64> = yeni.iter().filter_map(|n| n.yas_ms).collect();
    let hz = ortalama(&hizlar).map(|ort| Hiz { ort, en_az: hizlar.iter().copied().fold(f64::MAX, f64::min) });
    let yas_ms = ortalama(&yaslar).map(|ort| Deger { ort, tepe: yaslar.iter().copied().fold(f64::MIN, f64::max) });
    (hz.is_some() || yas_ms.is_some()).then(|| TopicKaydi { ad: i.topic.clone(), hz, yas_ms })
}

#[cfg(test)]
mod testler {
    use super::*;
    use crate::gecici::GeciciKlasor;
    use ortak::ayar::{ros_topic_gecerli, Ayar, EN_COK_ROS_TOPIC};
    use robotik::sozlesme::{topic_gecerli, EN_COK_IZLENEN};
    use std::os::unix::fs::PermissionsExt;
    use std::time::{Duration, Instant};

    /// Sözleşmeye uyan küçük köprü. Kip, `$1` yerine betiğe gömülür: `olagan`, `cokuyor`, `susuyor`.
    const SAHTE: &str = r#"#!/bin/sh
kip=KIP
echo x >> KAYIT
[ $kip = susuyor ] && exec sleep 60
echo '{"tur":"surum","sozlesme":1}'
echo '{"tur":"hazir","ros":"humble"}'
echo '{"tur":"kayboldu","dugum":"/lidar","zaman_ms":7}'
echo '{"tur":"kayboldu","dugum":"/_ros2cli_1","zaman_ms":8}'
read komut
echo '{"tur":"cevap","komut":"izle","topic":"/t","sonuc":"tamam"}'
echo '{"tur":"olcum","zaman_ms":1000,"topicler":[{"topic":"/t","durum":"olculuyor","hz":20,"yas_ms":2}]}'
echo '{"tur":"olcum","zaman_ms":2000,"topicler":[{"topic":"/t","durum":"olculuyor","hz":10,"yas_ms":4}]}'
[ $kip = cokuyor ] && exit 7
read bitti
"#;

    fn sahte(g: &GeciciKlasor, kip: &str) -> RosKaydedici {
        let yol = g.yol().join("kopru.sh");
        let kayit = g.yol().join("kayit");
        std::fs::write(&yol, SAHTE.replace("KIP", kip).replace("KAYIT", kayit.to_str().unwrap())).unwrap();
        std::fs::set_permissions(&yol, std::fs::Permissions::from_mode(0o700)).unwrap();
        let a = robotik::Ayar {
            kopru_yolu: Some(yol),
            ilk_deneme_ms: 20,
            en_cok_deneme: 2,
            kapanma_bekleme_ms: 100,
            sonlandirma_bekleme_ms: 500,
            ..Default::default()
        };
        RosKaydedici::yeni(&["/t".to_owned()], a)
    }

    /// Koşul sağlanana kadar okur, gelenlerin hepsini verir. Hiçbir okuma beklememeli.
    fn topla(r: &mut RosKaydedici, bitti: impl Fn(&RosKaydedici, &[RosKaydi]) -> bool) -> Vec<RosKaydi> {
        let (mut hepsi, son) = (Vec::new(), Instant::now() + Duration::from_secs(20));
        while !bitti(r, &hepsi) {
            assert!(Instant::now() < son, "beklenen veri gelmedi: {hepsi:?}");
            hepsi.extend(r.al());
            std::thread::sleep(Duration::from_millis(5));
        }
        hepsi
    }

    fn hizlar(k: &[RosKaydi]) -> Vec<f64> {
        k.iter().flat_map(|r| &r.topicler).filter_map(|t| t.hz).map(|h| h.en_az).collect()
    }

    #[test]
    fn kapaliyken_kopru_baslamaz() {
        let ac = |m: &str| RosKaydedici::ac(&Ayar::metinden(m).kara_kutu).is_some();
        assert!(!ac(""));
        assert!(!ac("kara_kutu: {ros_topicleri: [/a]}"));
        assert!(!ac("kara_kutu: {acik: false, ros_kaydi: true}"));
    }

    #[test]
    fn topic_kurali_kopruyle_ayni() {
        assert_eq!(EN_COK_ROS_TOPIC, EN_COK_IZLENEN);
        let (tam, uzun) = (format!("/{}", "a".repeat(255)), format!("/{}", "a".repeat(256)));
        let adlar = ["/a", "/robot/tarama_2", "/_g/b", "", "/", "a", "/a/", "//a", "/2a", "/a b", "/a\"", "/a\n", "/ş", "/a?"];
        for ad in adlar.into_iter().chain([tam.as_str(), &uzun]) {
            assert_eq!(ros_topic_gecerli(ad), topic_gecerli(ad), "{ad}");
        }
    }

    #[test]
    fn veri_bir_kez_verilir() {
        let g = GeciciKlasor::yeni();
        let mut r = sahte(&g, "olagan");
        let k = topla(&mut r, |r, _| r.son_nokta_ms == 2000);
        let kayip: Vec<_> = k.iter().flat_map(|r| &r.kaybolanlar).collect();
        assert_eq!(kayip, [&KaybolanDugum { ad: "/lidar".into(), son_gorulme_ms: 7 }]);
        assert_eq!(hizlar(&k).last(), Some(&10.0));
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(r.al(), None);
    }

    #[test]
    fn coken_kopru_yalniz_ros_kaydini_durdurur() {
        let g = GeciciKlasor::yeni();
        let mut r = sahte(&g, "cokuyor");
        topla(&mut r, |r, _| r.durma_bildirildi);
        // İlk başlatma ve iki yeniden deneme; sonra eski değerler yinelenmez, süreç açılmaz.
        let baslatma = || std::fs::read_to_string(g.yol().join("kayit")).unwrap().lines().count();
        assert_eq!(baslatma(), 3);
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!((r.al(), baslatma()), (None, 3));
    }

    #[test]
    fn takilan_kopru_okumayi_bekletmez() {
        let g = GeciciKlasor::yeni();
        let mut r = sahte(&g, "susuyor");
        let bas = Instant::now();
        for _ in 0..100 {
            assert_eq!(r.al(), None);
        }
        assert!(bas.elapsed() < Duration::from_millis(500), "{:?}", bas.elapsed());
        let bas = Instant::now();
        drop(r);
        assert!(bas.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn dinlenen_ag_ve_node_sayisi() {
        let g = GeciciKlasor::yeni();
        let yol = g.yol().join("kopru.sh");
        // Domain yalnız ortam değişkeniyle gelir; sahte köprü gördüğünü geri söyler.
        let betik = r#"#!/bin/sh
echo '{"tur":"surum","sozlesme":1}'
echo '{"tur":"hazir","ros":"humble","domain":'$ROS_DOMAIN_ID'}'
echo '{"tur":"dugumler","tur_no":1,"parca":1,"parca_sayisi":1,"dugumler":[{"ad":"k","uzay":"/","kendi":true,"durum":"var"},{"ad":"_d","uzay":"/","gizli":true,"durum":"var"},{"ad":"e","uzay":"/","durum":"kayboldu"}]}'
echo '{"tur":"durum","kesif_ms":3}'
read bitti
"#;
        std::fs::write(&yol, betik).unwrap();
        std::fs::set_permissions(&yol, std::fs::Permissions::from_mode(0o700)).unwrap();
        let ortam = vec![("ROS_DOMAIN_ID".to_owned(), "5".to_owned())];
        for (domain, beklenen) in [(Some(42), 42), (None, 5)] {
            let a = robotik::Ayar { kopru_yolu: Some(yol.clone()), ortam: ortam.clone(), domain, ..Default::default() };
            let mut r = RosKaydedici::yeni(&[], a);
            let k = topla(&mut r, |_, k| k.iter().any(|k| k.dugum_sayisi.is_some()));
            let k = k.last().unwrap();
            assert_eq!((k.domain, k.dugum_sayisi), (Some(beklenen), Some(0)));
        }
    }

    #[test]
    fn geri_alinan_saat_ve_dusen_kayiplar() {
        // Köprüsüz: ROS ve betik aranmasın diye başlatılmaz.
        let kopru = Kopru::yeni(robotik::Ayar::default());
        let mut r = RosKaydedici {
            kopru,
            degisim_no: 0,
            son_nokta_ms: 9000,
            son_kaybolan: None,
            durma_bildirildi: false,
        };
        let kayip = |no: std::ops::Range<u64>| -> Vec<Kaybolan> {
            no.map(|i| Kaybolan { dugum: format!("/n{i}"), zaman_ms: i }).collect()
        };
        let mut al = |liste: &[Kaybolan]| {
            let g = Goruntu { kaybolanlar: liste.to_vec(), ..Default::default() };
            r.goruntuden(&g).map_or(0, |k| k.kaybolanlar.len())
        };
        assert_eq!([al(&kayip(0..3)), al(&kayip(0..3)), al(&kayip(1..5))], [3, 0, 2]);
        // Son görülen listeden düşmüş: araya giren herkes yeni sayılır.
        assert_eq!([al(&kayip(50..60)), al(&[])], [10, 0]);
        // İzlenen nokta kalmadıysa saat bilgisi de sıfırlanır.
        assert_eq!(r.son_nokta_ms, 0);
    }
}
