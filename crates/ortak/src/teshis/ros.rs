//! ROS kaydındaki yavaşlamalar ve o anda bilgisayarın durumu. Saf kurallar; cümle üretmez.
//!
//! Aynı anda olmak neden olduğunu göstermez. Bu yüzden sonuç `teshis::Sonuc` değil `EslikEdenDurum`dur ve
//! önem taşımaz; durumun düşüşten önce de sürüp sürmediği ayrıca söylenir.

use super::{Bakis, Kanit, Sonuc, Tur, EN_UZUN_ARA_MS};
use crate::ayar::TeshisAyari;
use crate::kayit::{birlestir, Hiz, Kayit};

/// Topic hızının alışılmış hızın altında kaldığı aralık. Sınırları kayıt aralığı kadar kabadır; köprü hızı
/// kayan pencerede ölçtüğü için başlangıç ayrıca birkaç saniye geç görünebilir.
#[derive(Debug, Clone, PartialEq)]
pub struct HizDususu {
    /// Güvenilmez metin; biçimlendirme olarak yorumlanmamalı.
    pub topic: String,
    pub baslangic_ms: u64,
    pub bitis_ms: u64,
    /// Verilen son kayıtta hâlâ düşük.
    pub suruyor: bool,
    /// Yalnız düşüşten önceki kayıtlardan öğrenilen hız.
    pub beklenen_hz: f64,
    pub en_dusuk_hz: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum EslikTuru {
    IsiKismasi,
    CpuDoygunlugu,
    BellekBeklemesi,
    DiskBeklemesi,
}

/// Düşüşle aynı anda görülen durum. Düşüşün nedeni olduğu anlamına gelmez.
#[derive(Debug, Clone, PartialEq)]
pub struct EslikEdenDurum {
    pub tur: EslikTuru,
    /// Bakılan aralıkta sürdüğü toplam süre.
    pub sure_sn: f64,
    /// En önemlisi başta; okunamayan ölçü listede yoktur.
    pub kanit: Vec<Kanit>,
    /// Yalnız `CpuDoygunlugu`: yükün çoğunu yapan program. Belirgin değilse `None`.
    pub program: Option<String>,
    /// Hız düşmeden önce de vardı; düşüşle ilgisi daha zayıftır.
    pub onceden_de_vardi: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RosOlayi {
    pub dusus: HizDususu,
    /// Boşsa "belirgin bir durum yok".
    pub eslik_edenler: Vec<EslikEdenDurum>,
}

/// Kayıtlardaki bütün düşüşler ve eşlik eden durumlar, başlangıç sırasıyla. Kayıtlar zaman sırasında olmalı.
pub fn ros_olaylari(kayitlar: &[Kayit], a: &TeshisAyari) -> Vec<RosOlayi> {
    let olay = |dusus: HizDususu| RosOlayi {
        eslik_edenler: eslik_edenler(kayitlar, dusus.baslangic_ms, dusus.bitis_ms, a),
        dusus,
    };
    hiz_dususleri(kayitlar, a).into_iter().map(olay).collect()
}

/// Düzenli hızı olmayan topic'te alışılmış hız öğrenilemez, sonuç boş kalır. Ölçülmeyen süre (uyku, köprünün
/// kapalı olması, yayıncının gitmesi) düşüşü bitirir. Kalıcı yavaşlatılan topic, düşük kaldığı sürece düşük görünür.
pub fn hiz_dususleri(kayitlar: &[Kayit], a: &TeshisAyari) -> Vec<HizDususu> {
    let mut adlar: Vec<&str> =
        kayitlar.iter().filter_map(|k| k.ros.as_ref()).flat_map(|r| &r.topicler).map(|t| t.ad.as_str()).collect();
    adlar.sort_unstable();
    adlar.dedup();
    let mut sonuc: Vec<HizDususu> = adlar.into_iter().flat_map(|ad| topic_dususleri(kayitlar, ad, a)).collect();
    sonuc.sort_by_key(|d| d.baslangic_ms);
    sonuc
}

fn topic_hizi(k: &Kayit, topic: &str) -> Option<Hiz> {
    k.ros.as_ref()?.topicler.iter().find(|t| t.ad == topic)?.hz
}

fn topic_dususleri(kayitlar: &[Kayit], topic: &str, a: &TeshisAyari) -> Vec<HizDususu> {
    let esik = |beklenen: f64| beklenen * (1.0 - a.ros_dusus_yuzde as f64 / 100.0);
    let mut hepsi: Vec<HizDususu> = Vec::new();
    for (i, k) in kayitlar.iter().enumerate() {
        let bitisik = i > 0 && {
            let onceki = kayitlar[i - 1].zaman_ms;
            onceki <= k.zaman_ms && k.baslangic_ms().saturating_sub(onceki) <= EN_UZUN_ARA_MS
        };
        let hiz = topic_hizi(k, topic);
        if let Some(d) = hepsi.last_mut().filter(|d| d.suruyor) {
            match hiz.filter(|h| bitisik && h.ort < esik(d.beklenen_hz)) {
                Some(h) => {
                    d.bitis_ms = k.zaman_ms;
                    d.en_dusuk_hz = d.en_dusuk_hz.min(h.en_az);
                    continue;
                }
                None => d.suruyor = false,
            }
        }
        let Some(h) = hiz else { continue };
        if let Some(beklenen_hz) = beklenen_hz(&kayitlar[..i], k, topic, a).filter(|b| h.ort < esik(*b)) {
            hepsi.push(HizDususu {
                topic: topic.to_owned(),
                baslangic_ms: k.baslangic_ms(),
                bitis_ms: k.zaman_ms,
                suruyor: true,
                beklenen_hz,
                en_dusuk_hz: h.en_az,
            });
        }
    }
    hepsi.retain(|d| d.bitis_ms - d.baslangic_ms >= a.ros_en_az_sn * 1000);
    hepsi
}

/// `k`den önceki `ros_gecmis_sn` içinde, küçük oynamalarla en az `ros_ogrenme_sn` korunan en yüksek hız.
fn beklenen_hz(oncekiler: &[Kayit], k: &Kayit, topic: &str, a: &TeshisAyari) -> Option<f64> {
    let bas = k.baslangic_ms().saturating_sub(a.ros_gecmis_sn * 1000);
    let mut hizlar: Vec<(f64, u64)> = oncekiler
        .iter()
        .rev()
        .take_while(|o| o.zaman_ms > bas)
        .filter_map(|o| Some((topic_hizi(o, topic).filter(|h| h.ort > 0.0)?.ort, o.sure_ms)))
        .collect();
    hizlar.sort_by(|x, y| y.0.total_cmp(&x.0));
    let (mut son, mut sure) = (0, 0u64);
    for i in 0..hizlar.len() {
        let alt = hizlar[i].0 * (1.0 - a.ros_tolerans_yuzde as f64 / 100.0);
        while son < hizlar.len() && hizlar[son].0 >= alt {
            sure = sure.saturating_add(hizlar[son].1);
            son += 1;
        }
        if sure >= a.ros_ogrenme_sn * 1000 {
            return Some(hizlar[(i + son) / 2].0);
        }
        sure -= hizlar[i].1;
    }
    None
}

/// Hız düşerken bilgisayarın durumu. Zamanlar Unix zamanı; pencere canlı izlemede bulduğu düşüşü de verebilir.
///
/// Düşüşün başına bakılır: `ros_pay_sn` öncesinden, en çok `pencere_sn` sonrasına kadar. Uzun bir düşüşün
/// ortasında başlayan durum eşlik etmiş sayılmaz.
pub fn eslik_edenler(kayitlar: &[Kayit], baslangic_ms: u64, bitis_ms: u64, a: &TeshisAyari) -> Vec<EslikEdenDurum> {
    let bas = baslangic_ms.saturating_sub(a.ros_pay_sn * 1000);
    let son = bitis_ms.min(baslangic_ms.saturating_add(a.pencere_sn * 1000));
    let o_an: Vec<Kayit> =
        kayitlar.iter().filter(|k| k.zaman_ms > bas && k.baslangic_ms() < son).cloned().collect();
    let once_bas = bas.saturating_sub(a.pencere_sn * 1000);
    let once: Vec<Kayit> =
        kayitlar.iter().filter(|k| k.zaman_ms > once_bas && k.zaman_ms <= bas).cloned().collect();
    let onceki_turler: Vec<Tur> = durumlar(&once, a).into_iter().map(|s| s.tur).collect();
    let mut sonuc: Vec<EslikEdenDurum> = durumlar(&o_an, a)
        .into_iter()
        .filter_map(|s| {
            let tur = match s.tur {
                Tur::CpuIsinma => EslikTuru::IsiKismasi,
                Tur::CpuDoygun => EslikTuru::CpuDoygunlugu,
                Tur::BellekBaskisi => EslikTuru::BellekBeklemesi,
                Tur::DiskBekleme => EslikTuru::DiskBeklemesi,
                Tur::GpuIsinma | Tur::GpuGucSiniri | Tur::GpuSiniri => return None,
            };
            let onceden_de_vardi = onceki_turler.contains(&s.tur);
            Some(EslikEdenDurum { tur, sure_sn: s.sure_sn, kanit: s.kanit, program: s.program, onceden_de_vardi })
        })
        .collect();
    sonuc.sort_by_key(|e| (e.onceden_de_vardi, e.tur));
    sonuc
}

/// Teşhisin kuralları ve eşikleri; hiçbiri öbürünü yutmaz, çünkü burada neden aranmaz.
fn durumlar(kayitlar: &[Kayit], a: &TeshisAyari) -> Vec<Sonuc> {
    let Some(ozet) = birlestir(kayitlar) else { return Vec::new() };
    let b = Bakis { kayitlar, ozet: &ozet, gereken_ms: a.ros_eslik_sn * 1000, a };
    [b.cpu_isinma(), b.cpu_doygun(), b.bellek(), b.disk()].into_iter().flatten().collect()
}

#[cfg(test)]
mod testler {
    use super::super::Olcu;
    use super::*;
    use crate::ayar::Ayar;
    use crate::kayit::{Deger, Program, RosKaydi, TopicKaydi};

    fn ayar() -> TeshisAyari {
        Ayar::metinden("").teshis
    }

    const BAS: u64 = 1_000_000;

    /// 10 saniyelik ardışık kayıtlar, ilki `BAS`ta başlar; `None`: topic ölçülmedi.
    fn seri(hizlar: &[(usize, Option<f64>)]) -> Vec<Kayit> {
        let hepsi = hizlar.iter().flat_map(|(n, hz)| std::iter::repeat_n(*hz, *n));
        hepsi
            .enumerate()
            .map(|(i, hz)| {
                // Gerçekteki gibi küçük oynama.
                let hz = hz.map(|h| h * (1.0 - 0.01 * (i % 3) as f64));
                let topic = |h| TopicKaydi { ad: "/t".into(), hz: Some(Hiz { ort: h, en_az: h }), yas_ms: None };
                Kayit {
                    zaman_ms: BAS + (i as u64 + 1) * 10_000,
                    sure_ms: 10_000,
                    ros: hz.map(|h| RosKaydi { topicler: vec![topic(h)], ..Default::default() }),
                    ..Default::default()
                }
            })
            .collect()
    }

    fn araliklar(k: &[Kayit]) -> Vec<(u64, u64, bool)> {
        let sn = |ms: u64| (ms - BAS) / 1000;
        hiz_dususleri(k, &ayar()).iter().map(|d| (sn(d.baslangic_ms), sn(d.bitis_ms), d.suruyor)).collect()
    }

    fn turler(o: &RosOlayi) -> Vec<EslikTuru> {
        o.eslik_edenler.iter().map(|e| e.tur).collect()
    }

    fn d(x: f64) -> Option<Deger> {
        Some(Deger::tek(x))
    }

    #[test]
    fn dusus_bulunur_ve_biter() {
        let k = seri(&[(6, Some(20.0)), (3, Some(5.0)), (3, Some(20.0))]);
        assert_eq!(araliklar(&k), [(60, 90, false)]);
        assert_eq!(araliklar(&k[..8]), [(60, 80, true)]);
        let s = &hiz_dususleri(&k, &ayar())[0];
        assert!((s.beklenen_hz - 20.0).abs() < 0.5 && s.en_dusuk_hz < 5.0 && s.topic == "/t");
    }

    #[test]
    fn ogrenilmemis_kucuk_ve_duzensiz_degisim_dusus_degil() {
        assert_eq!(araliklar(&seri(&[(2, Some(20.0)), (5, Some(5.0))])), []);
        assert_eq!(araliklar(&seri(&[(6, Some(20.0)), (5, Some(17.0))])), []);
        assert_eq!(araliklar(&seri(&[(6, Some(5.0)), (6, Some(20.0))])), []);
        let mut duzensiz = seri(&[(40, Some(1.0))]);
        for (i, k) in duzensiz.iter_mut().enumerate() {
            let h = [90.0, 3.0, 40.0, 15.0, 61.0, 8.0, 25.0][i % 7];
            k.ros.as_mut().unwrap().topicler[0].hz = Some(Hiz { ort: h, en_az: h });
        }
        // Her hız 300 saniyede en çok 5 kez yinelenir; öğrenme süresi 60 saniyeyken öğrenilemez.
        assert!(hiz_dususleri(&duzensiz, &TeshisAyari { ros_ogrenme_sn: 60, ..ayar() }).is_empty());
        assert!(hiz_dususleri(&[], &ayar()).is_empty());
    }

    #[test]
    fn susan_topic_dusus_olculmeyen_sure_degil() {
        assert_eq!(araliklar(&seri(&[(6, Some(20.0)), (2, Some(0.0))])), [(60, 80, true)]);
        assert_eq!(araliklar(&seri(&[(6, Some(20.0)), (4, None), (3, Some(20.0))])), []);
        // Köprü arada kapanırsa düşüş bölünür.
        let k = seri(&[(6, Some(20.0)), (2, Some(5.0)), (2, None), (2, Some(5.0))]);
        assert_eq!(araliklar(&k), [(60, 80, false), (100, 120, true)]);
        // Uykuda geçen süre düşüşe katılmaz.
        let mut k = seri(&[(6, Some(20.0)), (4, Some(5.0))]);
        k[8..].iter_mut().for_each(|k| k.zaman_ms += 3_600_000);
        assert_eq!(araliklar(&k), [(60, 80, false)]);
    }

    #[test]
    fn eski_hiz_unutulur() {
        // 300 saniyeden uzun ara verilince önceki hız artık beklenmez.
        assert_eq!(araliklar(&seri(&[(6, Some(20.0)), (31, None), (6, Some(5.0))])), []);
    }

    #[test]
    fn topicler_ayri_degerlendirilir() {
        let mut k = seri(&[(6, Some(20.0)), (3, Some(5.0))]);
        for k in &mut k {
            let hz = Some(Hiz { ort: 1.0, en_az: 1.0 });
            k.ros.as_mut().unwrap().topicler.insert(0, TopicKaydi { ad: "/a".into(), hz, yas_ms: None });
        }
        assert_eq!(araliklar(&k), [(60, 90, true)]);
    }

    #[test]
    fn dususe_eslik_eden_durum_kanitiyla_doner() {
        let mut k = seri(&[(6, Some(20.0)), (3, Some(5.0)), (3, Some(20.0))]);
        for k in &mut k[6..9] {
            (k.cpu, k.cpu_baski) = (d(99.0), d(40.0));
            (k.cpu_isi_kisma_ms, k.cpu_sicaklik_c) = (Some(2000), d(94.0));
            k.program_sure_ms = 10_000;
            k.programlar = vec![Program { ad: "derleyici".into(), cpu: Deger::tek(80.0), ..Default::default() }];
        }
        let o = ros_olaylari(&k, &ayar());
        assert_eq!(o.len(), 1);
        assert_eq!(turler(&o[0]), [EslikTuru::IsiKismasi, EslikTuru::CpuDoygunlugu]);
        let [isi, doygun] = &o[0].eslik_edenler[..] else { panic!() };
        assert_eq!((isi.sure_sn, isi.onceden_de_vardi, isi.kanit[0].olcu), (30.0, false, Olcu::IsiKismaYuzde));
        // Pay yüzünden önceki kayıt da bakılan aralıktadır; ortalama onu da kapsar.
        assert_eq!((isi.kanit[0].deger, isi.kanit[1].deger), (15.0, 94.0));
        assert_eq!(doygun.program.as_deref(), Some("derleyici"));
        assert!(doygun.kanit.iter().any(|k| k.olcu == Olcu::CpuBeklemeYuzde));
    }

    #[test]
    fn bellek_ve_disk_birlikte_soylenir_sakin_bilgisayarda_liste_bos() {
        let mut k = seri(&[(6, Some(20.0)), (3, Some(5.0))]);
        assert_eq!(turler(&ros_olaylari(&k, &ayar())[0]), []);
        k[7].bellek_baski = d(30.0);
        k[7].disk_baski = d(60.0);
        let beklenen = [EslikTuru::BellekBeklemesi, EslikTuru::DiskBeklemesi];
        assert_eq!(turler(&ros_olaylari(&k, &ayar())[0]), beklenen);
        // Eşiğin altı durum sayılmaz.
        (k[7].bellek_baski, k[7].disk_baski) = (d(9.0), d(19.0));
        assert_eq!(turler(&ros_olaylari(&k, &ayar())[0]), []);
    }

    #[test]
    fn pay_biraz_once_biteni_yakalar_uzagi_almaz() {
        let dolu = |i: usize| {
            let mut k = seri(&[(8, Some(20.0)), (12, Some(5.0))]);
            k[i].disk_baski = d(50.0);
            k
        };
        // Düşüş 80. saniyede görünür.
        assert_eq!(turler(&ros_olaylari(&dolu(7), &ayar())[0]), [EslikTuru::DiskBeklemesi]);
        assert_eq!(turler(&ros_olaylari(&dolu(6), &ayar())[0]), []);
        let paysiz = TeshisAyari { ros_pay_sn: 0, ..ayar() };
        assert_eq!(turler(&ros_olaylari(&dolu(7), &paysiz)[0]), []);
        // Düşüşün başından `pencere_sn` sonrasına bakılmaz.
        assert_eq!(turler(&ros_olaylari(&dolu(13), &ayar())[0]), [EslikTuru::DiskBeklemesi]);
        assert_eq!(turler(&ros_olaylari(&dolu(14), &ayar())[0]), []);
    }

    #[test]
    fn onceden_suren_durum_isaretlenir_ve_sona_gecer() {
        let mut k = seri(&[(8, Some(20.0)), (3, Some(5.0))]);
        k.iter_mut().for_each(|k| k.cpu_isi_kisma_ms = Some(3000));
        k[8].disk_baski = d(50.0);
        let e = &ros_olaylari(&k, &ayar())[0].eslik_edenler;
        let sirali: Vec<_> = e.iter().map(|e| (e.tur, e.onceden_de_vardi)).collect();
        assert_eq!(sirali, [(EslikTuru::DiskBeklemesi, false), (EslikTuru::IsiKismasi, true)]);
    }

    #[test]
    fn canli_dusus_ve_uzun_ozet_kaydi() {
        // Pencerenin canlı bulduğu düşüş, kayıt sınırlarına oturmaz.
        let mut k = seri(&[(6, None)]);
        k[3].cpu_isi_kisma_ms = Some(5000);
        assert_eq!(eslik_edenler(&k, BAS + 33_000, BAS + 41_000, &ayar()).len(), 1);
        assert!(eslik_edenler(&k, BAS + 53_000, BAS + 58_000, &ayar()).is_empty());
        assert!(eslik_edenler(&[], 0, u64::MAX, &ayar()).is_empty());
        // 5 dakikalık özetler.
        let mut o = seri(&[(2, Some(20.0)), (1, Some(12.0))]);
        for (i, k) in o.iter_mut().enumerate() {
            (k.zaman_ms, k.sure_ms) = (BAS + (i as u64 + 1) * 300_000, 300_000);
        }
        assert_eq!(araliklar(&o), [(600, 900, true)]);
    }
}
