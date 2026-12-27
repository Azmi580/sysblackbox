//! Pencerenin okuduğu durum ve satırların ona işlenmesi.

use crate::ayar::Ayar;
use crate::gecmis::{BeklenenHiz, Dusus, Gecmis};
use crate::sozlesme::{
    Dugum, HataKodu, Kaybolan, KopruYuku, OlcumSatiri, RedNedeni, RosBilgisi, Satir, Topic, TopicOlcumu,
};
use std::sync::Arc;

/// Köprünün kendi sınırları bunun altında; bozuk köprüde bellek büyümesin diye.
const EN_COK_OGE: usize = 10_000;
const EN_COK_KAYBOLAN: usize = 100;

#[derive(Debug, Clone, Default, PartialEq)]
pub enum Durum {
    #[default]
    Kapali,
    RosYok,
    /// ROS var, köprü paketi kurulu değil.
    KopruYok,
    Basliyor,
    Calisiyor,
    /// Yalnız ROS 1: köprü çalışıyor, roscore cevap vermiyor. Listeler son bilinen haldir.
    RoscoreYok,
    /// Köprü başka bir sözleşme sürümü konuşuyor; kapatıldı, yeniden denenmez.
    SurumUyusmuyor { gelen: u32 },
    Hata {
        neden: HataNedeni,
        /// Unix zamanı, milisaniye. `None`: vazgeçildi; `Kopru::baslat` yeniden dener.
        sonraki_deneme_ms: Option<u64>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HataNedeni {
    /// Betik çalıştırılamadı.
    Baslatilamadi,
    RosBaslamadi,
    /// Köprü kendiliğinden kapandı. Kod yoksa sinyalle ölmüştür.
    Kapandi { kod: Option<i32> },
    /// Köprü sürüyordu ama veri gelmedi; kapatıldı.
    Dondu,
}

/// Köprünün o anki resmi. Kopyalamak ucuzdur: listeler paylaşılır.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Goruntu {
    /// Her değişiklikte artar; aynıysa yeniden çizmek gerekmez.
    pub degisim_no: u64,
    pub durum: Durum,
    pub ros: Option<RosBilgisi>,
    pub dugumler: Arc<Vec<Dugum>>,
    /// Sınırı aştığı için listeye girmeyen node sayısı.
    pub dugum_alinmayan: u64,
    pub topicler: Arc<Vec<Topic>>,
    pub topic_alinmayan: u64,
    /// `Kopru::izle` ile istenen topic'ler, ada göre sıralı.
    pub izlenenler: Vec<Izlenen>,
    /// Köprünün kendi yükü; çalışmıyorsa `None`.
    pub yuk: Option<KopruYuku>,
    /// En yenisi sonda.
    pub kaybolanlar: Vec<Kaybolan>,
    /// Bozuk ya da çok uzun olduğu için atılan satır sayısı.
    pub atilan_satir: u64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Izlenen {
    pub topic: String,
    /// Köprü bu topic'i izlemeyi reddetti.
    pub red: Option<RedNedeni>,
    /// Son ölçüm; köprü çalışmıyorsa `None`.
    pub olcum: Option<TopicOlcumu>,
    pub gecmis: Arc<Gecmis>,
    /// Hızın beklenenin altına düştüğü aralıklar, eskiden yeniye.
    pub dususler: Vec<Dusus>,
    /// Öğrenilen ya da ayarda verilen hız; henüz bilinmiyorsa `None`.
    pub beklenen: Option<BeklenenHiz>,
}

/// `Kopru::izle` çağrısının reddi.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IzlemeHatasi {
    GecersizTopic,
    /// Aynı anda en çok `sozlesme::EN_COK_IZLENEN` topic izlenir.
    SinirDolu,
}

/// Parçalı listeyi birleştirir. Parçalar sırayla gelir; eksik kalan tur atılır, eski liste durur.
struct Birlestirici<T> {
    tur_no: u64,
    alinan: u32,
    ogeler: Vec<T>,
}

impl<T> Default for Birlestirici<T> {
    fn default() -> Self {
        Birlestirici { tur_no: 0, alinan: 0, ogeler: Vec::new() }
    }
}

impl<T> Birlestirici<T> {
    fn ekle(&mut self, tur_no: u64, parca: u32, parca_sayisi: u32, ogeler: Vec<T>) -> Option<Vec<T>> {
        if parca == 1 {
            *self = Birlestirici { tur_no, alinan: 0, ogeler: Vec::new() };
        }
        if parca == 0 || tur_no != self.tur_no || parca != self.alinan + 1 {
            *self = Self::default();
            return None;
        }
        self.alinan = parca;
        self.ogeler.extend(ogeler);
        self.ogeler.truncate(EN_COK_OGE);
        (parca >= parca_sayisi).then(|| std::mem::take(self).ogeler)
    }
}

#[derive(Default)]
pub(crate) struct Model {
    pub g: Goruntu,
    dugumler: Birlestirici<Dugum>,
    topicler: Birlestirici<Topic>,
}

impl Model {
    /// Veri satırlarını işler. `Surum`, `Hata` ve `Cevap` sürecin sahibini ilgilendirir, burada atlanır.
    pub fn isle(&mut self, satir: Satir, a: &Ayar) {
        match satir {
            Satir::Hazir(b) => self.g.ros = Some(b),
            Satir::Dugumler(p) => {
                if let Some(l) = self.dugumler.ekle(p.tur_no, p.parca, p.parca_sayisi, p.dugumler) {
                    self.g.dugumler = Arc::new(l);
                    self.g.dugum_alinmayan = p.alinmayan;
                }
            }
            Satir::Topicler(p) => {
                if let Some(l) = self.topicler.ekle(p.tur_no, p.parca, p.parca_sayisi, p.topicler) {
                    self.g.topicler = Arc::new(l);
                    self.g.topic_alinmayan = p.alinmayan;
                }
            }
            Satir::Kayboldu(k) => {
                if self.g.kaybolanlar.len() >= EN_COK_KAYBOLAN {
                    self.g.kaybolanlar.remove(0);
                }
                self.g.kaybolanlar.push(k);
            }
            Satir::Olcum(o) => self.olcum(o, a),
            Satir::Durum(d) => self.g.yuk = Some(d),
            Satir::Surum(_) | Satir::Hata(_) | Satir::Cevap(_) | Satir::Taninmayan => {}
        }
    }

    fn olcum(&mut self, o: OlcumSatiri, a: &Ayar) {
        for t in o.topicler {
            // Bırakılan topic'in yoldaki son ölçümü listede yoktur, atlanır.
            let Ok(i) = self.g.izlenenler.binary_search_by(|i| i.topic.as_str().cmp(&t.topic)) else { continue };
            let i = &mut self.g.izlenenler[i];
            let gecmis = Arc::make_mut(&mut i.gecmis);
            gecmis.ekle(o.zaman_ms, &t, a.gecmis_boyu);
            let sonuc = gecmis.degerlendir(&a.hiz, a.beklenen_hz.get(&t.topic).copied());
            i.beklenen = sonuc.beklenen;
            i.dususler = sonuc.dususler;
            i.olcum = Some(t);
        }
    }

    /// İzlenen listesini istenene eşitler; kalanların geçmişi korunur. `istenen` sıralı olmalı.
    pub fn izlenenleri_esitle<'a>(&mut self, istenen: impl Iterator<Item = (&'a String, Option<RedNedeni>)>) {
        let mut eski = std::mem::take(&mut self.g.izlenenler).into_iter().peekable();
        for (topic, red) in istenen {
            while eski.next_if(|e| e.topic < *topic).is_some() {}
            let i = eski.next_if(|e| e.topic == *topic);
            self.g.izlenenler.push(Izlenen { topic: topic.clone(), red, ..i.unwrap_or_default() });
        }
    }

    /// Köprü durdu: anlık değerler artık geçersiz, listeler ve geçmiş son haliyle kalır.
    pub fn kopru_durdu(&mut self) {
        self.g.yuk = None;
        self.g.izlenenler.iter_mut().for_each(|i| i.olcum = None);
        self.dugumler = Birlestirici::default();
        self.topicler = Birlestirici::default();
    }

    /// Kullanıcı yeniden başlattı: arada ağ değişmiş olabilir, eski listeler gösterilmez.
    pub fn sifirla(&mut self) {
        let eski = std::mem::take(&mut self.g);
        self.g = Goruntu { degisim_no: eski.degisim_no, izlenenler: eski.izlenenler, ..Default::default() };
        self.kopru_durdu();
    }
}

/// Betiğin çıkış kodu ya da `hata` satırı ROS'un olmadığını söylüyor mu.
pub(crate) fn ros_yok(kod: Option<HataKodu>, cikis: Option<i32>) -> bool {
    kod == Some(HataKodu::RosYok) || (kod.is_none() && cikis == Some(3))
}

#[cfg(test)]
mod testler {
    use super::*;
    use crate::gecmis::HizKaynagi;
    use crate::sozlesme::OlcumDurumu;

    #[test]
    fn parcalar_birlesir_eksik_tur_atilir() {
        let mut b = Birlestirici::default();
        assert_eq!(b.ekle(1, 1, 1, vec![1]), Some(vec![1]));
        assert_eq!(b.ekle(2, 1, 2, vec![1]), None);
        assert_eq!(b.ekle(2, 2, 2, vec![2]), Some(vec![1, 2]));
        assert_eq!(b.ekle(3, 1, 3, vec![1]), None);
        assert_eq!(b.ekle(3, 3, 3, vec![3]), None);
        assert_eq!(b.ekle(4, 2, 2, vec![2]), None);
        assert_eq!(b.ekle(5, 1, 2, vec![1]), None);
        assert_eq!(b.ekle(6, 2, 2, vec![2]), None);
    }

    #[test]
    fn izlenen_degisince_kalanin_gecmisi_durur() {
        let a = Ayar { beklenen_hz: [("/b".to_string(), 10.0)].into(), ..Ayar::default() };
        let mut m = Model::default();
        let adlar = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let (ilk, son) = (adlar(&["/a", "/b"]), adlar(&["/0", "/b", "/c"]));
        m.izlenenleri_esitle(ilk.iter().map(|t| (t, None)));
        let olcum = |topic: &str| TopicOlcumu {
            topic: topic.into(),
            durum: OlcumDurumu::Olculuyor,
            hz: Some(5.0),
            ..Default::default()
        };
        let satir = OlcumSatiri { zaman_ms: 1, pencere_ms: 1, topicler: vec![olcum("/b"), olcum("/yok")] };
        m.isle(Satir::Olcum(satir), &a);
        m.izlenenleri_esitle(son.iter().map(|t| (t, None)));
        let boylar: Vec<_> = m.g.izlenenler.iter().map(|i| (i.topic.as_str(), i.gecmis.noktalar().len())).collect();
        assert_eq!(boylar, [("/0", 0), ("/b", 1), ("/c", 0)]);
        assert_eq!(m.g.izlenenler[1].beklenen.map(|b| (b.hz, b.kaynak)), Some((10.0, HizKaynagi::Verilen)));
        m.sifirla();
        assert!(m.g.izlenenler[1].olcum.is_none() && m.g.izlenenler[1].gecmis.noktalar().len() == 1);
    }
}
